//! What the books hold for the 13th salary against what they should, and the
//! entry that the user confirms to close the gap, for example after switching the
//! monthly booking on during a year.

use konto_common::error::AppError;
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;

use super::journal_service::JournalService;
use super::payroll_accrual::{
    approved_lines, booked, database, journal_lines, owed, record, Movement, Share,
};
use super::payroll_settings_service::PayrollSettingsService;

#[derive(Debug, Clone)]
pub struct AccrualRow {
    pub employee_id: String,
    pub employee_name: String,
    pub year: i32,
    pub booked: Share,
    pub expected: Share,
}

#[derive(Debug, Clone)]
pub struct AccrualStatus {
    pub enabled: bool,
    /// Latest year with an approved run: the one a catch-up entry is for.
    pub year: Option<i32>,
    pub rows: Vec<AccrualRow>,
}

impl AccrualStatus {
    /// What the catch-up entry would book, with contributions. Negative releases.
    pub fn catch_up(&self) -> Decimal {
        let of_year = self.rows.iter().filter(|r| Some(r.year) == self.year);
        if !self.enabled {
            return Decimal::ZERO;
        }
        of_year.map(|r| r.expected.total() - r.booked.total()).sum()
    }
}

/// Latest year with approved runs and the date of its last run.
async fn latest_run(db: &DatabaseConnection) -> Result<Option<(i32, chrono::NaiveDate)>, AppError> {
    let runs = PayrollRunRepo::find_all(db).await.map_err(database)?;
    Ok(runs
        .iter()
        .filter(|r| r.approved_at.is_some())
        .max_by_key(|r| (r.period_year, r.period_month))
        .map(|r| (r.period_year, r.run_date)))
}

pub async fn status(db: &DatabaseConnection) -> Result<AccrualStatus, AppError> {
    let latest = latest_run(db).await?;
    let booked = booked(db).await?;
    let mut rows = Vec::new();
    let mut enabled = false;
    let mut year_lines = Default::default();
    let settings = match latest {
        Some((year, _)) => {
            year_lines = approved_lines(db, year).await?;
            let settings = PayrollSettingsService::for_year(db, year).await?;
            enabled = settings.thirteenth_accrual;
            Some(settings)
        }
        None => {
            if let Some(any) = PayrollSettingsService::list(db).await?.first() {
                enabled = any.thirteenth_accrual;
            }
            None
        }
    };
    let year = latest.map(|(year, _)| year);
    let people = EmployeeRepo::find_all(db).await.map_err(database)?;
    for person in people {
        // Earlier years keep their liability until it is paid.
        for ((_, of_year), share) in booked.iter().filter(|((id, y), _)| *id == person.id && Some(*y) != year) {
            if *share != Share::default() {
                rows.push(row(&person, *of_year, *share, *share));
            }
        }
        let (Some(year), Some(settings)) = (year, settings.as_ref()) else { continue };
        let have = booked.get(&(person.id.clone(), year)).copied().unwrap_or_default();
        let lines = year_lines.get(&person.id).map(Vec::as_slice).unwrap_or_default();
        let expected = owed(&person, settings, lines);
        if have != Share::default() || (enabled && expected != Share::default()) {
            rows.push(row(&person, year, have, expected));
        }
    }
    Ok(AccrualStatus { enabled, year, rows })
}

fn row(
    person: &konto_db::entities::employee::Model,
    year: i32,
    booked: Share,
    expected: Share,
) -> AccrualRow {
    AccrualRow {
        employee_id: person.id.clone(),
        employee_name: format!("{} {}", person.first_name, person.last_name),
        year,
        booked,
        expected,
    }
}

/// Book the difference. `confirmed` is the total the user has seen.
pub async fn catch_up(
    db: &DatabaseConnection,
    confirmed: Decimal,
    user_id: &str,
) -> Result<AccrualStatus, AppError> {
    let now = status(db).await?;
    let total = now.catch_up();
    if total.is_zero() {
        return Err(AppError::Validation("There is nothing to catch up".into()));
    }
    if (total - confirmed).abs() >= Decimal::new(1, 2) {
        return Err(AppError::Conflict(format!(
            "The amount has changed to {total:.2}. Look at it again before booking."
        )));
    }
    let Some((year, date)) = latest_run(db).await? else {
        return Err(AppError::Validation("There is no approved payroll run yet".into()));
    };
    let movements: Vec<Movement> = now
        .rows
        .iter()
        .filter(|r| r.year == year && r.expected != r.booked)
        .map(|r| Movement { employee_id: r.employee_id.clone(), year, share: r.expected.less(r.booked) })
        .collect();
    let lines = journal_lines(db, &movements).await?;
    let (entry, _) = JournalService::create(
        db,
        date,
        &format!("13th salary {year}: catch-up of the monthly booking"),
        Some(format!("13-CATCHUP-{year}")),
        None,
        None,
        Some(user_id.to_string()),
        lines,
    )
    .await?;
    JournalService::post_entry(db, &entry.id).await?;
    record(db, &movements, None, &entry.id).await?;
    status(db).await
}
