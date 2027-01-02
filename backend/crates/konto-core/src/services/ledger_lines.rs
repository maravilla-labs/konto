//! The journal lines that make up balances. Every report reads them here, so
//! that all of them count the same bookings.

use chrono::NaiveDate;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{journal_entry, journal_line};
use sea_orm::*;

use super::year_openings;

/// Posted lines with their entry, without repeated year openings.
pub async fn counted(
    db: &DatabaseConnection,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<(journal_line::Model, journal_entry::Model)>, AppError> {
    let left_out = year_openings::find(db).await?.left_out();
    let mut query = journal_line::Entity::find()
        .find_also_related(journal_entry::Entity)
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .order_by_asc(journal_entry::Column::Date);
    if let Some(from) = from {
        query = query.filter(journal_entry::Column::Date.gte(from));
    }
    if let Some(to) = to {
        query = query.filter(journal_entry::Column::Date.lte(to));
    }
    let rows = query.all(db).await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(rows
        .into_iter()
        .filter_map(|(line, entry)| entry.map(|e| (line, e)))
        .filter(|(_, e)| !left_out.contains(&e.id))
        .collect())
}
