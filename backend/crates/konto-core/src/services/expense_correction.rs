//! "Correct" for approved and paid expenses.

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::{account, expense, expense_payment_export, expense_vat, vat_rate};
use konto_db::repository::expense_category_repo::ExpenseCategoryRepo;
use konto_db::repository::expense_repo::ExpenseRepo;
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;

use super::expense_correction_booking::{self as booking, filed_corrections, Booking, FiledCorrection};
use super::expense_difference;
use super::expense_foreign;
use super::expense_service::{compute_vat, ExpenseAmount, ExpenseService};
use super::journal_service::JournalService;
use super::{vat_filing, vat_received};

pub use super::expense_correction_booking::Answers;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// The corrected values; what is `None` stays.
#[derive(Default)]
pub struct Change {
    /// Without a new amount the total of the receipt stays.
    pub amount: Option<ExpenseAmount>,
    pub vat_rate_id: Option<Option<String>>,
    pub category_id: Option<Option<String>>,
    pub contact_id: Option<Option<String>>,
    pub project_id: Option<Option<String>>,
    pub currency_id: Option<String>,
    pub description: Option<String>,
    pub expense_date: Option<NaiveDate>,
    pub answers: Answers,
}

#[derive(Serialize)]
pub struct Values {
    pub description: String,
    pub expense_date: NaiveDate,
    pub currency_id: String,
    pub category_id: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
    pub vat_rate_id: Option<String>,
    pub amount: Decimal,
    pub vat_amount: Decimal,
    pub total: Decimal,
}

impl From<&expense::Model> for Values {
    fn from(e: &expense::Model) -> Self {
        Self {
            description: e.description.clone(),
            expense_date: e.expense_date,
            currency_id: e.currency_id.clone(),
            category_id: e.category_id.clone(),
            contact_id: e.contact_id.clone(),
            project_id: e.project_id.clone(),
            vat_rate_id: e.vat_rate_id.clone(),
            amount: e.amount,
            vat_amount: e.vat_amount,
            total: e.total,
        }
    }
}

#[derive(Serialize)]
pub struct Line {
    pub account_number: i32,
    pub account_name: String,
    pub debit: Decimal,
    pub credit: Decimal,
}

#[derive(Serialize)]
pub struct PlannedEntry {
    pub kind: &'static str,
    pub date: NaiveDate,
    pub lines: Vec<Line>,
}

/// What a correction would do, shown before anything is booked.
#[derive(Serialize)]
pub struct Preview {
    pub old: Values,
    pub new: Values,
    pub difference: Decimal,
    pub entries: Vec<PlannedEntry>,
    /// What goes to returns already handed in instead of the current one.
    pub filed_corrections: Vec<FiledCorrection>,
    /// Added to what is still to be paid; below zero the supplier owes it.
    pub open_difference: Decimal,
    pub bank_matched: bool,
    pub needs_vat_answer: bool,
    pub needs_bank_answer: bool,
    /// date_year_closed, date_vat_filed, project, payment_file
    pub warnings: Vec<&'static str>,
}

async fn changed(db: &impl ConnectionTrait, old: &expense::Model, change: &Change) -> Result<expense::Model, AppError> {
    let mut new = old.clone();
    let amount = change.amount.unwrap_or(ExpenseAmount::Gross(old.total));
    if amount.given() <= Decimal::ZERO {
        return Err(AppError::Validation("Amount must be greater than 0".into()));
    }
    if let Some(v) = &change.vat_rate_id { new.vat_rate_id = v.clone(); }
    if let Some(v) = &change.category_id { new.category_id = v.clone(); }
    if let Some(v) = &change.contact_id { new.contact_id = v.clone(); }
    if let Some(v) = &change.project_id { new.project_id = v.clone(); }
    if let Some(v) = &change.currency_id { new.currency_id = v.clone(); }
    if let Some(v) = &change.description { new.description = v.clone(); }
    if let Some(v) = change.expense_date { new.expense_date = v; }
    if let Some(id) = &new.category_id {
        ExpenseCategoryRepo::find_by_id(db, id).await.map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Expense category not found".into()))?;
    }
    // A description alone leaves the amounts exactly as they are.
    let as_before = match amount {
        ExpenseAmount::Gross(total) => total == old.total,
        ExpenseAmount::Net(net) => net == old.amount,
    };
    if !as_before || new.vat_rate_id != old.vat_rate_id {
        (new.amount, new.vat_amount) = compute_vat(db, amount, new.vat_rate_id.as_deref()).await?;
        new.total = new.amount + new.vat_amount;
    }
    Ok(new)
}

async fn plan(
    db: &impl ConnectionTrait,
    id: &str,
    change: &Change,
) -> Result<(expense::Model, expense::Model, Booking), AppError> {
    let old = ExpenseService::get_expense_model(db, id).await?;
    if old.from_books {
        return Err(AppError::Validation(
            "This expense was made from bookings that already existed, Konto booked nothing for it. Correct the \
             booking in the journal; then delete this record and create it again."
                .into(),
        ));
    }
    if old.status != "approved" && old.status != "paid" {
        return Err(AppError::Validation("Only approved or paid expenses are corrected; edit a pending one.".into()));
    }
    if old.expense_type != "single" {
        return Err(AppError::Validation("Expense reports cannot be corrected here. Book the correction in the journal.".into()));
    }
    let new = changed(db, &old, change).await?;
    let booking = booking::plan(db, &old, &new, &change.answers).await?;
    Ok((old, new, booking))
}

/// A changed date or currency needs the rate of that day: fetch it before.
async fn fetch_rate(db: &DatabaseConnection, id: &str, change: &Change) -> Result<(), AppError> {
    let old = super::expense_service::ExpenseService::get_expense_model(db, id).await?;
    let new = changed(db, &old, change).await?;
    if old.currency_id != new.currency_id || old.expense_date != new.expense_date {
        super::document_rate::ensure(db, Some(&new.currency_id), new.expense_date).await?;
    }
    Ok(())
}

pub async fn preview(db: &DatabaseConnection, id: &str, change: &Change) -> Result<Preview, AppError> {
    fetch_rate(db, id, change).await?;
    let (old, new, booking) = plan(db, id, change).await?;
    let mut entries = Vec::new();
    for entry in &booking.entries {
        let mut lines = Vec::new();
        for line in &entry.lines {
            let account = account::Entity::find_by_id(&line.account_id).one(db).await.map_err(db_err)?
                .ok_or_else(|| AppError::NotFound("Account not found".into()))?;
            lines.push(Line {
                account_number: account.number,
                account_name: account.name,
                debit: line.debit_amount,
                credit: line.credit_amount,
            });
        }
        entries.push(PlannedEntry { kind: entry.kind, date: entry.date, lines });
    }
    let mut warnings = booking.warnings.clone();
    if old.project_id.is_some() || new.project_id.is_some() {
        warnings.push("project");
    }
    let exported = expense_payment_export::Entity::find()
        .filter(expense_payment_export::Column::ExpenseId.eq(id))
        .count(db).await.map_err(db_err)?;
    if old.status == "approved" && exported > 0 {
        warnings.push("payment_file");
    }
    Ok(Preview {
        filed_corrections: filed_corrections(db, &booking).await?,
        difference: new.total - old.total,
        old: (&old).into(),
        new: (&new).into(),
        entries,
        open_difference: booking.open.0,
        bank_matched: booking.bank_matched,
        needs_vat_answer: booking.needs_vat_answer,
        needs_bank_answer: booking.needs_bank_answer,
        warnings,
    })
}

/// Books the correction, all of it or nothing. Returns the old and new values.
pub async fn apply(
    db: &DatabaseConnection,
    id: &str,
    change: &Change,
    user_id: &str,
) -> Result<(expense::Model, Values, Values), AppError> {
    fetch_rate(db, id, change).await?;
    let _matching = super::settling_lock::lock_matching().await;
    let _settling = super::settling_lock::lock_settling().await;
    let txn = db.begin().await.map_err(db_err)?;
    let (old, new, booking) = plan(&txn, id, change).await?;
    if booking.needs_vat_answer {
        return Err(AppError::Validation("Say whether the VAT return for that time has been handed in.".into()));
    }
    if booking.needs_bank_answer {
        return Err(AppError::Validation("Say whether the bank paid the corrected amount.".into()));
    }
    if (old.amount, old.vat_amount, &old.vat_rate_id) != (new.amount, new.vat_amount, &new.vat_rate_id) {
        // The split of a bill with several rates no longer holds.
        expense_vat::Entity::delete_many().filter(expense_vat::Column::ExpenseId.eq(id)).exec(&txn).await.map_err(db_err)?;
    }
    let number = old.expense_number.clone().unwrap_or_else(|| old.id.clone());
    let (before, after) = (Values::from(&old), Values::from(&new));
    let mut approval = old.journal_entry_id.clone();
    let mut payment_entry = None;
    for entry in booking.entries {
        let currency = (entry.kind != "payment").then(|| new.currency_id.clone());
        let title = match entry.kind {
            "reversal" => format!("Correction of expense {number}: reversal"),
            "booking" => format!("Correction of expense {number}"),
            _ => format!("Correction of the payment of {number}"),
        };
        let (made, lines) = JournalService::create(
            &txn, entry.date, &title, Some(format!("COR-{number}")), currency, entry.exchange_rate,
            Some(user_id.to_string()), entry.lines,
        )
        .await?;
        if let Some((account, change)) = &entry.foreign {
            expense_foreign::note(&txn, &lines, account, *change).await?;
        }
        JournalService::post_entry(&txn, &made.id).await?;
        if let Some(period) = entry.corrects {
            vat_filing::remember(&txn, &made.id, period).await?;
        }
        match (entry.kind, old.journal_entry_id.as_deref()) {
            ("reversal", Some(first)) => {
                vat_filing::replaces(&txn, &made.id, first, entry.date).await?;
                vat_received::follow(&txn, first, &made.id).await?;
            }
            ("booking", _) if entry.corrects.is_some() => vat_received::apply(&txn, &new, &made.id).await?,
            _ => {}
        }
        match entry.kind {
            "booking" => approval = Some(made.id),
            "payment" => payment_entry = Some(made.id),
            _ => {}
        }
    }
    let json = |v: &Values| serde_json::to_string(v).ok();
    expense_difference::record(&txn, id, "corrected", user_id, (json(&before), json(&after)), booking.open, payment_entry).await?;

    let mut model: expense::ActiveModel = old.into();
    model.description = Set(new.description);
    model.expense_date = Set(new.expense_date);
    model.currency_id = Set(new.currency_id);
    model.category_id = Set(new.category_id);
    model.contact_id = Set(new.contact_id);
    model.project_id = Set(new.project_id);
    model.vat_rate_id = Set(new.vat_rate_id);
    model.amount = Set(new.amount);
    model.vat_amount = Set(new.vat_amount);
    model.total = Set(new.total);
    model.journal_entry_id = Set(approval);
    model.updated_at = Set(Utc::now().naive_utc());
    let saved = ExpenseRepo::update(&txn, model).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)?;
    tracing::info!(expense_id = %id, action = "corrected", "Expense corrected");
    Ok((saved, before, after))
}

/// Expenses with VAT recorded since assistants could enter them without it being
/// taken out of the total, and not looked at yet.
pub async fn to_check(db: &DatabaseConnection) -> Result<Vec<expense::Model>, AppError> {
    let since = NaiveDate::from_ymd_opt(2026, 12, 29).and_then(|d| d.and_hms_opt(0, 0, 0)).unwrap_or_default();
    let found = expense::Entity::find()
        .filter(expense::Column::Status.is_in(["approved", "paid"]))
        .filter(expense::Column::ExpenseType.eq("single"))
        .filter(expense::Column::VatAmount.gt(0.0))
        .filter(expense::Column::CreatedAt.gte(since))
        .filter(expense::Column::CreatedAt.lt(updated_at(db).await?))
        .order_by_asc(expense::Column::ExpenseDate)
        .all(db).await.map_err(db_err)?;
    let mut open = Vec::new();
    for exp in found {
        let rate = match &exp.vat_rate_id {
            Some(id) => vat_rate::Entity::find_by_id(id).one(db).await.map_err(db_err)?,
            None => None,
        };
        if rate.is_some() && expense_difference::history(db, &exp.id).await?.is_empty() {
            open.push(exp);
        }
    }
    Ok(open)
}

/// When these books got the version with "Correct". What is entered from then on
/// is not in doubt.
async fn updated_at(db: &DatabaseConnection) -> Result<chrono::NaiveDateTime, AppError> {
    let query = Statement::from_string(
        db.get_database_backend(),
        "SELECT applied_at FROM seaql_migrations WHERE version = 'm20240101_000131_expense_corrections'",
    );
    let seconds: i64 = db.query_one(query).await.map_err(db_err)?
        .ok_or_else(|| AppError::Database("migration 131 is not recorded".into()))?
        .try_get("", "applied_at").map_err(db_err)?;
    Ok(chrono::DateTime::from_timestamp(seconds, 0).unwrap_or_default().naive_utc())
}

/// The person compared it with the receipt and it is right.
pub async fn mark_checked(db: &DatabaseConnection, id: &str, user_id: &str) -> Result<(), AppError> {
    ExpenseService::get_expense_model(db, id).await?;
    let none = (Decimal::ZERO, Decimal::ZERO);
    expense_difference::record(db, id, "checked", user_id, (None, None), none, None).await?;
    Ok(())
}
