//! Which VAT returns were handed in. Konto does not send them, so a person says so.

use chrono::{Datelike, NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::{vat_prior_correction, vat_return_filed};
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
    vat_prior_correction::ActiveModel {
        journal_entry_id: Set(entry_id.to_string()),
        period_from: Set(period.0),
        period_to: Set(period.1),
    }
    .insert(db)
    .await
    .map_err(db_err)?;
    Ok(())
}
