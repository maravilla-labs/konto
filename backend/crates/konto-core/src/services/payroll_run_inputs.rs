//! What the calculation of a payroll run needs from the runs so far.

use std::collections::HashMap;

use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::payroll_setting;
use konto_db::repository::employee_leave_repo::EmployeeLeaveRepo;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use sea_orm::ConnectionTrait;
use sea_orm::{DbErr};

use super::payroll_details::PayrollLineDetails;
use super::payroll_thirteenth::Fixed;
use super::payroll_year::{EarlierLine, YearSoFar};

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

/// Amounts set by hand, by employee. They stay when a run is calculated again.
pub async fn fixed_thirteenths(
    db: &impl ConnectionTrait,
    run_id: &str,
) -> Result<HashMap<String, Fixed>, AppError> {
    let lines = PayrollRunLineRepo::find_by_run(db, run_id).await.map_err(database)?;
    Ok(lines
        .into_iter()
        .filter_map(|l| {
            let set = PayrollLineDetails::read(l.details.as_deref())?.thirteenth?;
            set.fixed.then_some((l.employee_id, Fixed { amount: set.amount, previous_year: set.previous_year }))
        })
        .collect())
}

/// Approved other months of the same year, by employee. A run looks at the
/// earlier ones; a correction also at the later ones.
pub async fn years_so_far(
    db: &impl ConnectionTrait,
    year: i32,
    month: i32,
    settings: &payroll_setting::Model,
) -> Result<HashMap<String, YearSoFar>, AppError> {
    let mut years: HashMap<String, YearSoFar> = HashMap::new();
    for earlier in PayrollRunRepo::find_all(db).await.map_err(database)? {
        let approved = earlier.status == PayrollRunStatus::Approved.as_str()
            || earlier.status == PayrollRunStatus::Paid.as_str();
        if !approved || earlier.period_year != year || earlier.period_month == month {
            continue;
        }
        for line in PayrollRunLineRepo::find_by_run(db, &earlier.id).await.map_err(database)? {
            let entry = EarlierLine::new(&line, settings);
            let mine = years.entry(line.employee_id).or_default();
            mine.months(earlier.period_month, month).insert(earlier.period_month, entry);
        }
    }
    // A corrected month counts as it is now; the latest correction is last.
    for c in PayrollCorrectionRepo::find_all(db).await.map_err(database)? {
        if c.year != year || c.month == month {
            continue;
        }
        if let Some(details) = PayrollLineDetails::read(Some(&c.details)) {
            let entry = EarlierLine { details, without_details: false };
            let mine = years.entry(c.employee_id).or_default();
            let months = mine.months(c.month, month);
            // A later month counts only when it was run.
            if c.month < month || months.contains_key(&c.month) {
                months.insert(c.month, entry);
            }
        }
    }
    for leave in EmployeeLeaveRepo::find_all(db).await.map_err(database)? {
        years.entry(leave.employee_id.clone()).or_default().leaves.push(leave);
    }
    Ok(years)
}
