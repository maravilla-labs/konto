//! Salaries paid by a bank transaction. The wages were booked when the payroll
//! run was approved, so they are never booked here again.
use konto_common::enums::{ExpenseStatus, JournalStatus, PayrollRunStatus};
use konto_common::error::AppError;
use konto_db::entities::{payout_entry, payroll_run};
use konto_db::repository::bank_match_repo::BankMatchRepo;
use konto_db::repository::payout_entry_repo::PayoutEntryRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::bank_match_targets::Booked;
use super::bank_reconciliation_service::{db_err, Context, Part};
use super::journal_service::JournalService;
use super::payroll_run_service::PAYOUT_LINE;

/// Added to the remembered status of a payout whose run was marked as paid by hand.
const RUN_WAS_PAID: &str = "+run_paid";

async fn payout(db: &impl ConnectionTrait, id: &str) -> Result<payout_entry::Model, AppError> {
    let found = PayoutEntryRepo::find_by_id(db, id).await.map_err(db_err)?;
    found.ok_or_else(|| AppError::NotFound("Payout entry not found".into()))
}

async fn run(db: &impl ConnectionTrait, id: &str) -> Result<payroll_run::Model, AppError> {
    let found = PayrollRunRepo::find_by_id(db, id).await.map_err(db_err)?;
    found.ok_or_else(|| AppError::NotFound("Payroll run not found".into()))
}

pub(super) async fn is_matched(db: &impl ConnectionTrait, payout_id: &str) -> Result<bool, AppError> {
    Ok(!BankMatchRepo::find_by_target(db, "payout", payout_id).await.map_err(db_err)?.is_empty())
}

pub(super) fn not_allowed() -> AppError {
    AppError::Forbidden("Only an administrator can match or undo salary payments. Please ask an administrator to do it.".into())
}

async fn set_run(db: &impl ConnectionTrait, run: payroll_run::Model, paid_at: Option<chrono::NaiveDateTime>) -> Result<(), AppError> {
    let status = if paid_at.is_some() { PayrollRunStatus::Paid } else { PayrollRunStatus::Approved };
    let mut model: payroll_run::ActiveModel = run.into();
    model.status = Set(status.to_string());
    model.paid_at = Set(paid_at);
    model.updated_at = Set(chrono::Utc::now().naive_utc());
    PayrollRunRepo::update(db, model).await.map_err(db_err)?;
    Ok(())
}

impl Context<'_> {
    /// Replaces a whole payroll run by its payouts.
    pub async fn expand(&self, parts: &[Part], may_change_payroll: bool) -> Result<Vec<Part>, AppError> {
        let mut all = Vec::new();
        for part in parts {
            if matches!(part.kind.as_str(), "payout" | "payroll_run") && !may_change_payroll {
                return Err(not_allowed());
            }
            if part.kind != "payroll_run" {
                all.push(part.clone());
                continue;
            }
            if part.amount.is_some() {
                return Err(AppError::Validation("A payroll run is matched as a whole. Match single payouts instead.".into()));
            }
            let before = all.len();
            for entry in PayoutEntryRepo::find_by_run_id(self.db, &part.target_id).await.map_err(db_err)? {
                if entry.amount > Decimal::ZERO && !is_matched(self.db, &entry.id).await? {
                    all.push(Part { kind: "payout".into(), target_id: entry.id, ..Part::default() });
                }
            }
            if all.len() == before {
                return Err(AppError::Validation(
                    "This payroll run has no payout left to match. If it has none at all, prepare the payouts of the run first.".into(),
                ));
            }
        }
        Ok(all)
    }

    pub async fn pay_salary(&self, part: &Part) -> Result<Booked, AppError> {
        if self.incoming() {
            return Err(AppError::Validation("Nothing was booked: money that came in cannot pay a salary.".into()));
        }
        if self.bank.currency_id.as_deref().is_some_and(|c| c != self.base.id) {
            return Err(AppError::Validation(format!("Salaries can only be matched on an account in {}.", self.base.code)));
        }
        let entry = payout(self.db, &part.target_id).await?;
        if is_matched(self.db, &entry.id).await? {
            return Err(AppError::Conflict("This salary is already matched with another bank transaction".into()));
        }
        if part.amount.is_some_and(|a| a != entry.amount) {
            return Err(AppError::Validation(format!("Nothing was booked: this payout is {:.2}.", entry.amount)));
        }
        let run = run(self.db, &entry.payroll_run_id).await?;
        let entry_id = self.take_from_bank(&run, &entry).await?;

        let paid_at = self.tx.transaction_date.and_time(chrono::NaiveTime::MIN);
        let run_was_paid = run.status == PayrollRunStatus::Paid.as_str();
        let before = format!("{}{}", entry.status, if run_was_paid { RUN_WAS_PAID } else { "" });
        let booked = self.booked("payout", part, entry.amount, entry_id);
        if entry.status != ExpenseStatus::Paid.as_str() {
            let mut model: payout_entry::ActiveModel = entry.into();
            model.status = Set(ExpenseStatus::Paid.to_string());
            model.paid_at = Set(Some(paid_at));
            model.updated_at = Set(chrono::Utc::now().naive_utc());
            PayoutEntryRepo::update(self.db, model).await.map_err(db_err)?;
        }
        let all = PayoutEntryRepo::find_by_run_id(self.db, &run.id).await.map_err(db_err)?;
        if !run_was_paid && all.iter().all(|e| e.status == ExpenseStatus::Paid.as_str() || e.amount.is_zero()) {
            set_run(self.db, run, Some(paid_at)).await?;
        }
        Ok(Booked { status_before: Some(before), ..booked })
    }

    /// Approving the run took the salaries from one account. Only if the money left
    /// another one, the amount moves between the two.
    async fn take_from_bank(&self, run: &payroll_run::Model, payout: &payout_entry::Model) -> Result<Option<String>, AppError> {
        let missing = || AppError::Validation(
            "The wages of this payroll run are not in the journal. Approve the run first, or correct its reversed entry.".into(),
        );
        let entry_id = run.journal_entry_id.as_deref().ok_or_else(missing)?;
        let (entry, lines) = JournalService::get_by_id(self.db, entry_id).await?;
        if entry.status != JournalStatus::Posted.as_str() {
            return Err(missing());
        }
        let line = lines.iter().find(|l| l.credit_amount > Decimal::ZERO && l.description.as_deref() == Some(PAYOUT_LINE));
        let from = &line.ok_or_else(missing)?.account_id;
        if *from == self.ledger {
            return Ok(None);
        }
        Ok(Some(self.book(-payout.amount, from, &payout.payment_reference).await?))
    }
}

/// Opens a payout again as it was before the match.
pub(super) async fn undo(db: &impl ConnectionTrait, payout_id: &str, before: &str) -> Result<(), AppError> {
    let entry = payout(db, payout_id).await?;
    let status = before.trim_end_matches(RUN_WAS_PAID);
    if status == ExpenseStatus::Paid.as_str() {
        return Ok(());
    }
    let run = run(db, &entry.payroll_run_id).await?;
    let mut model: payout_entry::ActiveModel = entry.into();
    model.status = Set(status.to_string());
    model.paid_at = Set(None);
    model.updated_at = Set(chrono::Utc::now().naive_utc());
    PayoutEntryRepo::update(db, model).await.map_err(db_err)?;
    if run.status == PayrollRunStatus::Paid.as_str() && !before.ends_with(RUN_WAS_PAID) {
        set_run(db, run, None).await?;
    }
    Ok(())
}
