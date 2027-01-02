//! Fiscal years must not share days: a booking belongs to exactly one.

use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_common::enums::FiscalYearStatus;
use konto_db::entities::{fiscal_year, journal_entry};
use sea_orm::*;
use serde::Serialize;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct Overlap {
    pub first: String,
    pub second: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

fn shared(a: &fiscal_year::Model, start: NaiveDate, end: NaiveDate) -> bool {
    a.start_date <= end && start <= a.end_date
}

/// Every pair of years that share days.
pub async fn all(db: &DatabaseConnection) -> Result<Vec<Overlap>, AppError> {
    let mut years = fiscal_year::Entity::find().all(db).await.map_err(db_err)?;
    years.sort_by_key(|y| (y.start_date, y.end_date));
    let mut found = Vec::new();
    for (i, a) in years.iter().enumerate() {
        for b in years[i + 1..].iter().filter(|b| shared(a, b.start_date, b.end_date)) {
            found.push(Overlap {
                first: a.name.clone(),
                second: b.name.clone(),
                from: a.start_date.max(b.start_date),
                to: a.end_date.min(b.end_date),
            });
        }
    }
    Ok(found)
}

/// Refuses a year from `start` to `end` that shares days with another one.
/// `own` is the year being changed.
pub async fn refuse(
    db: &DatabaseConnection,
    own: Option<&str>,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<(), AppError> {
    let years = fiscal_year::Entity::find().all(db).await.map_err(db_err)?;
    match years.iter().find(|y| Some(y.id.as_str()) != own && shared(y, start, end)) {
        Some(y) => Err(AppError::Validation(format!(
            "These dates overlap the fiscal year {} ({} to {})",
            y.name, y.start_date, y.end_date
        ))),
        None => Ok(()),
    }
}

/// A closed year takes one change only: an end date that reaches into another
/// year is moved back, at most to the day before that year starts. A booking on
/// a released day must stay in a closed year, so nothing closed becomes open.
pub async fn ensure_end_correction(
    db: &DatabaseConnection,
    year: &fiscal_year::Model,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<(), AppError> {
    let refused = || AppError::Validation("Cannot edit a closed fiscal year".to_string());
    let years = fiscal_year::Entity::find().all(db).await.map_err(db_err)?;
    let others: Vec<_> = years.iter().filter(|y| y.id != year.id).collect();
    let next = others
        .iter()
        .filter(|y| y.start_date > year.start_date && y.start_date <= year.end_date)
        .map(|y| y.start_date)
        .min();
    let Some(next) = next else { return Err(refused()) };
    if start != year.start_date || end >= year.end_date || Some(end) < next.pred_opt() {
        return Err(refused());
    }
    let released = journal_entry::Entity::find()
        .filter(journal_entry::Column::Date.gt(end))
        .filter(journal_entry::Column::Date.lte(year.end_date))
        .all(db)
        .await
        .map_err(db_err)?;
    let closed = |date| {
        others
            .iter()
            .any(|y| y.status == FiscalYearStatus::Closed.as_str() && shared(y, date, date))
    };
    if let Some(e) = released.iter().find(|e| !closed(e.date)) {
        return Err(AppError::Validation(format!(
            "The booking of {} would no longer be in a closed fiscal year. Choose a later end date.",
            e.date
        )));
    }
    Ok(())
}
