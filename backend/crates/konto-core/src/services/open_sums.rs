//! What customers still owe and what is still to be paid, in the company's
//! currency at the rate it was booked with, so that it can be added up.

use chrono::NaiveDate;
use konto_common::enums::{ExpenseStatus, InvoiceStatus};
use konto_common::error::AppError;
use konto_db::entities::{currency, expense, invoice, journal_entry};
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

/// The rate of the booking, else the latest stored one. Refused without any: a
/// foreign amount is never counted one for one.
pub(super) async fn in_base(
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

/// Open amounts in one currency, not converted.
#[derive(Debug, Default, serde::Serialize)]
pub struct CurrencySum {
    pub currency: String,
    pub receivable: Decimal,
    pub payable: Decimal,
}

/// The same open amounts as above, each in its own currency.
pub async fn by_currency(db: &DatabaseConnection) -> Result<Vec<CurrencySum>, AppError> {
    let base = ExchangeRateService::base_currency(db).await?;
    let codes: std::collections::HashMap<String, String> =
        currency::Entity::find().all(db).await.map_err(db_err)?.into_iter().map(|c| (c.id, c.code)).collect();
    let code = |id: Option<&str>| id.and_then(|id| codes.get(id)).cloned().unwrap_or_else(|| base.code.clone());
    let mut sums = std::collections::BTreeMap::<String, CurrencySum>::new();
    for (inv, _) in invoices(db).await? {
        let open = open_amount(db, &inv).await?;
        sums.entry(code(inv.currency_id.as_deref())).or_default().receivable += open;
    }
    let approved = expense::Entity::find()
        .filter(expense::Column::Status.eq(ExpenseStatus::Approved.as_str()))
        .all(db)
        .await
        .map_err(db_err)?;
    let differences = expense_difference::all_open(db).await?;
    let payable = approved.into_iter().map(|e| (e.currency_id, e.total))
        .chain(differences.into_iter().filter(|d| d.1 > Decimal::ZERO).map(|d| (d.0.currency_id, d.1)));
    for (currency, amount) in payable {
        sums.entry(code(Some(&currency))).or_default().payable += amount;
    }
    Ok(sums.into_iter().map(|(currency, sum)| CurrencySum { currency, ..sum }).collect())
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
