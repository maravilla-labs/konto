//! The runs a correction looks at, and what it keeps of the corrected month.

use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::{employee, payroll_run};
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, DbErr};

use super::payroll_basis::LineBasis;
use super::payroll_calculation::{calculate_payroll_line, PayrollLineCalc};
use super::payroll_details::PayrollLineDetails;
use super::payroll_thirteenth::Fixed;
use super::payroll_year::YearSoFar;

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

/// Pay of an earlier year that went out with this month stays insured in it.
pub(super) fn keep_back_pay(
    calc: &mut PayrollLineCalc,
    before: Option<&PayrollLineDetails>,
    employee: &employee::Model,
    basis: &LineBasis,
    run: &payroll_run::Model,
    so_far: &YearSoFar,
    fixed: Option<Fixed>,
) {
    let back_pay: Decimal = before
        .map(|d| d.corrections.iter().filter(|c| c.year < run.period_year).map(|c| c.difference.gross_salary).sum())
        .unwrap_or_default();
    if back_pay.is_zero() {
        return;
    }
    let with_back = YearSoFar { back_pay, ..so_far.clone() };
    let with = calculate_payroll_line(employee, &basis.rates, run.run_date, &with_back, fixed).details;
    calc.details.ahv_basis = with.ahv_basis;
    calc.details.alv = with.alv;
    calc.details.uvg = with.uvg;
    calc.details.after_reference_age = with.after_reference_age;
    calc.details.ceilings_for_year = with.ceilings_for_year;
    calc.details.corrections = before.map(|d| d.corrections.clone()).unwrap_or_default();
}

pub(super) fn is_approved(run: &payroll_run::Model) -> bool {
    run.status == PayrollRunStatus::Approved.as_str() || run.status == PayrollRunStatus::Paid.as_str()
}

pub(super) async fn approved_run(db: &impl ConnectionTrait, year: i32, month: i32) -> Result<payroll_run::Model, AppError> {
    let runs = PayrollRunRepo::find_all(db).await.map_err(database)?;
    runs.into_iter()
        .find(|r| r.period_year == year && r.period_month == month && is_approved(r))
        .ok_or_else(|| AppError::Validation("Only a month with an approved payroll run can be corrected".into()))
}

pub(super) async fn approved_after(db: &impl ConnectionTrait, year: i32, month: i32) -> Result<Vec<i32>, AppError> {
    let runs = PayrollRunRepo::find_all(db).await.map_err(database)?;
    let mut later: Vec<i32> = runs.iter()
        .filter(|r| r.period_year == year && r.period_month > month && is_approved(r))
        .map(|r| r.period_month)
        .collect();
    later.sort_unstable();
    Ok(later)
}
