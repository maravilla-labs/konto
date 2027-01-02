//! Which VAT returns were handed in. Konto does not send them, so a person says so.

use chrono::{Datelike, NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::{journal_line, vat_prior_correction, vat_return_filed};
use sea_orm::*;
use uuid::Uuid;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// First and last day.
pub type Period = (NaiveDate, NaiveDate);

pub async fn list(db: &impl ConnectionTrait) -> Result<Vec<vat_return_filed::Model>, AppError> {
    vat_return_filed::Entity::find()
        .order_by_desc(vat_return_filed::Column::FromDate)
        .all(db)
        .await
        .map_err(db_err)
}

pub async fn mark(
    db: &DatabaseConnection,
    period: Period,
    filed_on: NaiveDate,
    user_id: &str,
) -> Result<vat_return_filed::Model, AppError> {
    if period.1 < period.0 {
        return Err(AppError::Validation("The period ends before it begins.".into()));
    }
    if list(db).await?.iter().any(|r| r.from_date <= period.1 && period.0 <= r.to_date) {
        return Err(AppError::Validation("A return covering part of this period is marked as handed in already.".into()));
    }
    vat_return_filed::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        from_date: Set(period.0),
        to_date: Set(period.1),
        filed_on: Set(filed_on),
        user_id: Set(Some(user_id.to_string())),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await
    .map_err(db_err)
}

pub async fn unmark(db: &DatabaseConnection, id: &str) -> Result<(), AppError> {
    let gone = vat_return_filed::Entity::delete_by_id(id).exec(db).await.map_err(db_err)?;
    if gone.rows_affected == 0 {
        return Err(AppError::NotFound("No such return".into()));
    }
    Ok(())
}

/// The handed-in return this day belongs to.
pub(super) async fn covering(db: &impl ConnectionTrait, date: NaiveDate) -> Result<Option<Period>, AppError> {
    Ok(list(db).await?.into_iter().find(|r| r.from_date <= date && date <= r.to_date).map(|r| (r.from_date, r.to_date)))
}

/// The quarter of a day, where nobody marked the return.
pub(super) fn quarter(date: NaiveDate) -> Period {
    let first = date.month0() / 3 * 3 + 1;
    let start = NaiveDate::from_ymd_opt(date.year(), first, 1).unwrap_or(date);
    let end = start.checked_add_months(chrono::Months::new(3)).and_then(|d| d.pred_opt()).unwrap_or(date);
    (start, end)
}

/// The period an entry corrects, if it was booked as such a correction.
pub(super) async fn corrects(db: &impl ConnectionTrait, entry_id: &str) -> Result<Option<Period>, AppError> {
    let found = vat_prior_correction::Entity::find_by_id(entry_id).one(db).await.map_err(db_err)?;
    Ok(found.map(|c| (c.period_from, c.period_to)))
}

pub(super) async fn remember(db: &impl ConnectionTrait, entry_id: &str, period: Period) -> Result<(), AppError> {
    note(db, entry_id, period, None).await
}

/// Whether the entry takes another one back.
pub(super) async fn is_counter(db: &impl ConnectionTrait, entry_id: &str) -> Result<bool, AppError> {
    let found = vat_prior_correction::Entity::find_by_id(entry_id).one(db).await.map_err(db_err)?;
    Ok(found.is_some_and(|n| n.reverses.is_some()))
}

/// Notes which entry the reversal of "Correct" takes back. Where no handed-in
/// return is concerned, it counts in the figures of its own date.
pub(super) async fn replaces(
    db: &impl ConnectionTrait,
    counter_id: &str,
    entry_id: &str,
    date: NaiveDate,
) -> Result<(), AppError> {
    let found = vat_prior_correction::Entity::find_by_id(counter_id).one(db).await.map_err(db_err)?;
    let mine = match found {
        Some(noted) => {
            let mut model: vat_prior_correction::ActiveModel = noted.into();
            model.reverses = Set(Some(entry_id.to_string()));
            return model.update(db).await.map(|_| ()).map_err(super::journal_reversal::database);
        }
        None => vat_prior_correction::ActiveModel {
            journal_entry_id: Set(counter_id.to_string()),
            period_from: Set(date),
            period_to: Set(date),
            noted_on: Set(chrono::Local::now().date_naive()),
            reverses: Set(Some(entry_id.to_string())),
            counted_on: Set(Some(date)),
        },
    };
    mine.insert(db).await.map(|_| ()).map_err(super::journal_reversal::database)
}

async fn note(
    db: &impl ConnectionTrait,
    entry_id: &str,
    period: Period,
    reverses: Option<&str>,
) -> Result<(), AppError> {
    vat_prior_correction::Entity::delete_by_id(entry_id).exec(db).await.map_err(db_err)?;
    vat_prior_correction::ActiveModel {
        journal_entry_id: Set(entry_id.to_string()),
        period_from: Set(period.0),
        period_to: Set(period.1),
        noted_on: Set(chrono::Local::now().date_naive()),
        reverses: Set(reverses.map(str::to_string)),
        counted_on: Set(None),
    }
    .insert(db)
    .await
    .map_err(super::journal_reversal::database)?;
    Ok(())
}

async fn has_vat(db: &impl ConnectionTrait, entry_id: &str) -> Result<bool, AppError> {
    let with_rate = journal_line::Entity::find()
        .filter(journal_line::Column::JournalEntryId.eq(entry_id))
        .filter(journal_line::Column::VatRateId.is_not_null())
        .count(db)
        .await
        .map_err(db_err)?;
    Ok(with_rate > 0)
}

/// The handed-in return an entry with VAT would change, if its date is in one.
pub(super) async fn changes_filed(
    db: &impl ConnectionTrait,
    entry_id: &str,
    date: NaiveDate,
) -> Result<Option<Period>, AppError> {
    let Some(period) = covering(db, date).await? else { return Ok(None) };
    Ok(has_vat(db, entry_id).await?.then_some(period))
}

/// Whatever is posted into a handed-in period afterwards was not declared with
/// it: kept apart, whichever way it was entered.
pub(super) async fn tag_late(db: &impl ConnectionTrait, entry_id: &str, date: NaiveDate) -> Result<(), AppError> {
    if let Some(period) = changes_filed(db, entry_id, date).await? {
        note(db, entry_id, period, None).await?;
    }
    Ok(())
}

/// Notes the counter-entry of one that was declared.
pub(super) async fn taken_back(
    db: &impl ConnectionTrait,
    counter_id: &str,
    entry_id: &str,
    period: Period,
) -> Result<(), AppError> {
    note(db, counter_id, period, Some(entry_id)).await?;
    super::vat_received::follow(db, entry_id, counter_id).await
}

pub(super) async fn was_taken_back(db: &impl ConnectionTrait, entry_id: &str) -> Result<bool, AppError> {
    let found = vat_prior_correction::Entity::find()
        .filter(vat_prior_correction::Column::Reverses.eq(entry_id))
        .count(db)
        .await
        .map_err(db_err)?;
    Ok(found > 0)
}
