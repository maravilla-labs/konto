//! What a correction comes to in the salary that will settle it. The difference
//! between the two months is one thing; the contributions on pay of an earlier
//! year and the withholding tax follow the month of payment.

use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::employee;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use sea_orm::ConnectionTrait;

use super::payroll_amounts::Amounts;
use super::payroll_back_pay;
use super::payroll_details::SettledCorrection;
use super::payroll_run_inputs::years_so_far;
use super::payroll_run_service::month_bounds;
use super::payroll_settings_service::PayrollSettingsService;

#[derive(Debug, Clone, Copy)]
pub struct Payment {
    /// The next salary run: the first month after the approved ones.
    pub year: i32,
    pub month: i32,
    pub amounts: Amounts,
}

/// None while the rates of the year of payment are missing.
pub async fn payment(
    db: &impl ConnectionTrait,
    employee: &employee::Model,
    correction: SettledCorrection,
) -> Result<Option<Payment>, AppError> {
    let runs = PayrollRunRepo::find_all(db).await.map_err(|e| AppError::Database(e.to_string()))?;
    let latest = runs
        .iter()
        .filter(|r| {
            r.status == PayrollRunStatus::Approved.as_str() || r.status == PayrollRunStatus::Paid.as_str()
        })
        .map(|r| (r.period_year, r.period_month))
        .max()
        .unwrap_or((correction.year, correction.month));
    let (year, month) = if latest.1 == 12 { (latest.0 + 1, 1) } else { (latest.0, latest.1 + 1) };
    let Ok(settings) = PayrollSettingsService::for_year(db, year).await else { return Ok(None) };

    let (first, last) = month_bounds(year, month)?;
    let mut mine = [correction];
    if employee.employment_start <= last && employee.employment_end.is_none_or(|end| end >= first) {
        let so_far = years_so_far(db, year, month, &settings).await?.remove(&employee.id).unwrap_or_default();
        payroll_back_pay::calculate(employee, &settings, last, &so_far, None, &mut mine);
    }
    payroll_back_pay::tax_of_payment_month(employee, &mut mine);
    let [correction] = mine;
    Ok(Some(Payment { year, month, amounts: correction.difference }))
}
