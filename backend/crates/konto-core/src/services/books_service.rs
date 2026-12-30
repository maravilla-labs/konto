//! What German books ask for beyond Swiss ones: nothing booked disappears or
//! changes (§ 146 (4) AO, GoBD Rz. 58-59 and 107-112), and a reported period can
//! be locked. Swiss books are not concerned.

use chrono::{Days, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{company_setting, journal_entry};
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, Set};

use super::chart_service::ChartKind;

fn database(e: sea_orm::DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// The settings of a company that keeps its books by German rules.
pub async fn german_company<C: ConnectionTrait>(db: &C) -> Result<Option<company_setting::Model>, AppError> {
    let company = company_setting::Entity::find().one(db).await.map_err(database)?;
    Ok(company.filter(|c| ChartKind::parse(&c.chart).is_some_and(ChartKind::is_german)))
}

async fn locked_until<C: ConnectionTrait>(db: &C) -> Result<Option<NaiveDate>, AppError> {
    Ok(german_company(db).await?.and_then(|c| c.books_locked_until))
}

/// Refuses a posting date in a locked period.
pub async fn ensure_unlocked<C: ConnectionTrait>(db: &C, date: NaiveDate) -> Result<(), AppError> {
    match locked_until(db).await? {
        Some(until) if date <= until => Err(AppError::Refused {
            code: "books_locked",
            message: format!("The books are locked up to {until}. Choose a later date."),
        }),
        _ => Ok(()),
    }
}

/// The day something arriving late is booked on: its own date, or the first day
/// after the lock.
pub async fn open_date<C: ConnectionTrait>(db: &C, date: NaiveDate) -> Result<NaiveDate, AppError> {
    let first_open = locked_until(db).await?.and_then(|d| d.checked_add_days(Days::new(1)));
    Ok(first_open.map_or(date, |open| date.max(open)))
}

/// Locks everything up to a day. A lock cannot be taken back.
pub async fn lock<C: ConnectionTrait>(db: &C, until: NaiveDate) -> Result<company_setting::Model, AppError> {
    let company = german_company(db)
        .await?
        .ok_or_else(|| AppError::Validation("Only German books are locked by period".into()))?;
    if until > chrono::Local::now().date_naive() {
        return Err(AppError::Validation("Only days that have passed can be locked".into()));
    }
    if company.books_locked_until.is_some_and(|locked| until <= locked) {
        return Err(AppError::Validation("The books are already locked up to this day".into()));
    }
    let drafts = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq("draft"))
        .filter(journal_entry::Column::Date.lte(until))
        .count(db)
        .await
        .map_err(database)?;
    if drafts > 0 {
        return Err(AppError::Refused {
            code: "books_drafts",
            message: format!("Post or delete the {drafts} draft entries up to {until} first."),
        });
    }
    let mut model: company_setting::ActiveModel = company.into();
    model.books_locked_until = Set(Some(until));
    model.update(db).await.map_err(database)
}

/// Booked receipts stay. `booked` says whether the document has been booked.
pub async fn ensure_removable<C: ConnectionTrait>(db: &C, booked: bool) -> Result<(), AppError> {
    if booked && german_company(db).await?.is_some() {
        return Err(AppError::Refused {
            code: "books_receipt",
            message: "This file belongs to a booking and stays with it.".into(),
        });
    }
    Ok(())
}
