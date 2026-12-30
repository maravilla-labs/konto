//! What customers still owe and what is still to be paid, in the company's
//! currency at the rate it was booked with, so that it can be added up.

use chrono::NaiveDate;
use konto_common::enums::{ExpenseStatus, InvoiceStatus};
use konto_common::error::AppError;
use konto_db::entities::{expense, invoice, journal_entry};
use rust_decimal::Decimal;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use super::cash_flow_service::AgingBucket;
use super::exchange_rate_service::ExchangeRateService;
use super::expense_difference;
use super::invoice_payments::open_amount;

fn db_err(e: sea_orm::DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Invoices that are not paid in full, with what is open.
pub async fn invoices(db: &DatabaseConnection) -> Result<Vec<(invoice::Model, Decimal)>, AppError> {
    let unpaid = [InvoiceStatus::Sent, InvoiceStatus::Overdue, InvoiceStatus::Partial].map(|s| s.as_str());
    let found = invoice::Entity::find().filter(invoice::Column::Status.is_in(unpaid)).all(db).await.map_err(db_err)?;
    let mut all = Vec::with_capacity(found.len());
    for inv in found {
        let open = open_amount(db, &inv).await?;
        let open = in_base(db, open, inv.journal_entry_id.as_deref(), inv.currency_id.as_deref(), inv.issue_date).await?;
        all.push((inv, open));
    }
    Ok(all)
}

/// Approved expenses that are not paid yet.
pub async fn expenses(db: &DatabaseConnection) -> Result<Vec<(expense::Model, Decimal)>, AppError> {
    let found = expense::Entity::find()
        .filter(expense::Column::Status.eq(ExpenseStatus::Approved.as_str()))
        .all(db)
        .await
        .map_err(db_err)?;
    let mut all = Vec::with_capacity(found.len());
    for exp in found {
        let open = in_base(db, exp.total, exp.journal_entry_id.as_deref(), Some(&exp.currency_id), exp.expense_date).await?;
        all.push((exp, open));
    }
    // A correction can leave something to pay on a paid expense.
    let differences = expense_difference::all_open(db).await?;
    all.extend(differences.into_iter().filter(|d| d.2 > Decimal::ZERO).map(|d| (d.0, d.2)));
    Ok(all)
}

/// The rate of the booking, else the one of the day.
async fn in_base(
    db: &DatabaseConnection,
    amount: Decimal,
    entry_id: Option<&str>,
    currency_id: Option<&str>,
    date: NaiveDate,
) -> Result<Decimal, AppError> {
    let booked = match entry_id {
        Some(id) => journal_entry::Entity::find_by_id(id).one(db).await.map_err(db_err)?.and_then(|e| e.exchange_rate),
        None => None,
    };
    let rate = match booked {
        Some(rate) => Some(rate),
        None => ExchangeRateService::rate_to_base(db, currency_id, date).await?,
    };
    Ok((amount * rate.unwrap_or(Decimal::ONE)).round_dp(2))
}

/// Sorted by how long they are overdue.
pub fn aging(items: impl IntoIterator<Item = (NaiveDate, Decimal)>) -> Vec<AgingBucket> {
    let today = chrono::Local::now().date_naive();
    let mut buckets = ["Current", "1-30 days", "31-60 days", "61-90 days", "90+ days"]
        .map(|name| AgingBucket { bucket: name.to_string(), count: 0, total: Decimal::ZERO });
    for (due, amount) in items {
        let index = match (today - due).num_days() {
            ..=0 => 0,
            1..=30 => 1,
            31..=60 => 2,
            61..=90 => 3,
            _ => 4,
        };
        buckets[index].count += 1;
        buckets[index].total += amount;
    }
    buckets.to_vec()
}
