use konto_common::error::AppError;
use konto_db::entities::{company_setting, employee, payroll_run, payroll_run_line, payroll_setting};
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use konto_db::repository::settings_repo::SettingsRepo;
use sea_orm::DatabaseConnection;

use super::payroll_settings_service::PayrollSettingsService;

/// What a payslip is made of.
pub(super) struct PayslipData {
    pub run: payroll_run::Model,
    pub line: payroll_run_line::Model,
    pub employee: employee::Model,
    pub settings: company_setting::Model,
    pub payroll_settings: payroll_setting::Model,
}

pub(super) async fn fetch_data(
    db: &DatabaseConnection,
    run_id: &str,
    employee_id: &str,
) -> Result<PayslipData, AppError> {
    let run = PayrollRunRepo::find_by_id(db, run_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound("Payroll run not found".into()))?;
    let lines = PayrollRunLineRepo::find_by_run(db, run_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    let line = lines
        .into_iter()
        .find(|l| l.employee_id == employee_id)
        .ok_or_else(|| AppError::NotFound("Payroll line not found for employee".into()))?;
    let employee = EmployeeRepo::find_by_id(db, employee_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound("Employee not found".into()))?;
    let settings = SettingsRepo::find(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound("Company settings not configured".into()))?;
    let payroll_settings = PayrollSettingsService::for_year(db, run.period_year).await?;

    Ok(PayslipData { run, line, employee, settings, payroll_settings })
}
