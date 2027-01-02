//! The account the wages of an approved run were booked from.

use konto_common::error::AppError;
use konto_db::entities::payroll_run;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use sea_orm::ConnectionTrait;

use super::journal_reversal::in_effect;
use super::journal_service::JournalService;
use super::payroll_run_service::PAYOUT_LINE;

/// From the entries the run made at approval, found by their ids: the salary
/// entry and those of the corrections it settled. Nothing else in the journal
/// counts, whatever it looks like.
pub(super) async fn find(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
) -> Result<Option<String>, AppError> {
    let mut ids = PayrollCorrectionRepo::entries_of_run(db, &run.id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    if let Some(id) = &run.journal_entry_id {
        let (entry, _) = JournalService::get_by_id(db, id).await?;
        // A reversed salary entry means the wages are not in the journal.
        if !in_effect(db, &entry).await? {
            return Ok(None);
        }
        ids.push(id.clone());
    }
    let mut accounts = Vec::new();
    for id in ids {
        let (entry, lines) = JournalService::get_by_id(db, &id).await?;
        if !in_effect(db, &entry).await? {
            continue;
        }
        let payouts = lines.into_iter().filter(|l| l.description.as_deref() == Some(PAYOUT_LINE));
        accounts.extend(payouts.map(|l| l.account_id));
    }
    accounts.sort();
    accounts.dedup();
    if accounts.len() > 1 {
        return Err(AppError::Validation(
            "The wages of this payroll run were booked from more than one account. Book this payment by hand.".into(),
        ));
    }
    Ok(accounts.pop())
}
