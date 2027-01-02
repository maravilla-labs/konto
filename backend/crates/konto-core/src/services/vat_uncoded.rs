//! Sales revenue that carries no VAT code, so that the VAT return misses it.

use chrono::NaiveDate;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::BTreeMap;

use super::report_types::UncodedBooking;

/// Class 3 of the Swiss chart: revenue from goods and services. Interest and
/// exchange differences sit elsewhere and belong to no VAT code.
const SALES: std::ops::Range<i32> = 3000..4000;

pub(super) async fn without_code(
    db: &DatabaseConnection,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<UncodedBooking>, AppError> {
    let db_err = |e: DbErr| AppError::Database(e.to_string());
    let rows = journal_line::Entity::find()
        .inner_join(journal_entry::Entity)
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .filter(journal_entry::Column::Date.between(from, to))
        .filter(journal_line::Column::VatRateId.is_null())
        .find_also_related(account::Entity)
        .all(db)
        .await
        .map_err(db_err)?;
    let mut sums: BTreeMap<String, Decimal> = BTreeMap::new();
    for (line, acct) in rows {
        if acct.is_some_and(|a| a.account_type == "revenue" && SALES.contains(&a.number)) {
            *sums.entry(line.journal_entry_id).or_default() += line.credit_amount - line.debit_amount;
        }
    }
    let mut found = Vec::new();
    for (id, amount) in sums {
        if amount.is_zero() {
            continue;
        }
        let Some(entry) = journal_entry::Entity::find_by_id(&id).one(db).await.map_err(db_err)? else { continue };
        // Closing a year empties the accounts; that is no sale.
        if entry.reference.as_deref().is_some_and(|r| r.starts_with("CLOSE-")) {
            continue;
        }
        found.push(UncodedBooking { entry_id: id, date: entry.date, description: entry.description, amount });
    }
    found.sort_by(|a, b| (a.date, &a.entry_id).cmp(&(b.date, &b.entry_id)));
    Ok(found)
}
