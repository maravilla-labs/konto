//! The first fiscal year and its twelve months.

use chrono::{Datelike, Months, NaiveDate, Utc};
use konto_common::enums::{FiscalPeriodStatus, FiscalYearStatus};
use konto_common::error::AppError;
use konto_db::entities::{fiscal_period, fiscal_year, journal_entry};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DbErr, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter, Set,
};
use uuid::Uuid;

/// Creates the current year, or moves the one created before the start month
/// was known. Books with entries keep theirs.
pub async fn ensure(db: &DatabaseConnection, start_month: u32) -> Result<(), AppError> {
    let first = first_day(chrono::Local::now().date_naive(), start_month)
        .ok_or_else(|| AppError::Internal("Invalid fiscal year start date".into()))?;
    let failed = |e: DbErr| AppError::Database(e.to_string());
    let years = fiscal_year::Entity::find().all(db).await.map_err(failed)?;
    match years.as_slice() {
        [] => create(db, first).await.map_err(failed),
        [year] if year.start_date.month() != start_month => {
            let entries = journal_entry::Entity::find().count(db).await.map_err(failed)?;
            if entries > 0 { Ok(()) } else { shift(db, year.clone(), first).await.map_err(failed) }
        }
        _ => Ok(()),
    }
}

/// Of the fiscal year `today` is in.
fn first_day(today: NaiveDate, start_month: u32) -> Option<NaiveDate> {
    let year = if today.month() < start_month { today.year() - 1 } else { today.year() };
    NaiveDate::from_ymd_opt(year, start_month, 1)
}

/// First and last day of `count` months, `offset` months after `first`.
fn span(first: NaiveDate, offset: u32, count: u32) -> (NaiveDate, NaiveDate) {
    let start = first + Months::new(offset);
    (start, (start + Months::new(count)).pred_opt().unwrap_or(start))
}

fn name(first: NaiveDate) -> String {
    match first.month() {
        1 => format!("FY {}", first.year()),
        _ => format!("FY {}/{}", first.year(), first.year() + 1),
    }
}

async fn create(db: &DatabaseConnection, first: NaiveDate) -> Result<(), DbErr> {
    let now = Utc::now().naive_utc();
    let year_id = Uuid::new_v4().to_string();
    let (start, end) = span(first, 0, 12);
    fiscal_year::ActiveModel {
        id: Set(year_id.clone()),
        name: Set(name(first)),
        start_date: Set(start),
        end_date: Set(end),
        status: Set(FiscalYearStatus::Open.to_string()),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(db)
    .await?;
    for i in 0..12 {
        let (start, end) = span(first, i, 1);
        fiscal_period::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            fiscal_year_id: Set(year_id.clone()),
            name: Set(format!("Period {}", i + 1)),
            start_date: Set(Some(start)),
            end_date: Set(Some(end)),
            period_number: Set(Some(i as i32 + 1)),
            status: Set(FiscalPeriodStatus::Open.to_string()),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

async fn shift(db: &DatabaseConnection, year: fiscal_year::Model, first: NaiveDate) -> Result<(), DbErr> {
    let periods = fiscal_period::Entity::find()
        .filter(fiscal_period::Column::FiscalYearId.eq(&year.id))
        .all(db)
        .await?;
    let (start, end) = span(first, 0, 12);
    let mut year = year.into_active_model();
    year.name = Set(name(first));
    year.start_date = Set(start);
    year.end_date = Set(end);
    year.update(db).await?;
    for period in periods {
        let Some(number @ 1..=12) = period.period_number else { continue };
        let (start, end) = span(first, number as u32 - 1, 1);
        let mut period = period.into_active_model();
        period.start_date = Set(Some(start));
        period.end_date = Set(Some(end));
        period.update(db).await?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_year_contains_today() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(first_day(day(2026, 3, 5), 1), Some(day(2026, 1, 1)));
        assert_eq!(first_day(day(2026, 3, 5), 7), Some(day(2025, 7, 1)));
        assert_eq!(first_day(day(2026, 7, 1), 7), Some(day(2026, 7, 1)));
        assert_eq!(span(day(2025, 7, 1), 0, 12), (day(2025, 7, 1), day(2026, 6, 30)));
        assert_eq!(span(day(2025, 7, 1), 7, 1), (day(2026, 2, 1), day(2026, 2, 28)));
    }
}
