//! Calculating an approved month again (TD-112). The approved run stays; the
//! difference is settled with a later salary.

use std::collections::HashMap;

use chrono::Utc;
use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::{employee, payroll_correction, payroll_run, payroll_run_line};
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use sea_orm::{DatabaseConnection, TransactionTrait, DbErr, Set};
use uuid::Uuid;

use super::payroll_amounts::Amounts;
use super::payroll_calculation::calculate_payroll_line;
use super::payroll_correction_notices::notices;
use super::payroll_details::{PayrollLineDetails, PayrollNotice};
use super::payroll_run_inputs::years_so_far;
use super::payroll_settings_service::PayrollSettingsService;
use super::payroll_thirteenth::{round2, Fixed};

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

fn stored<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, AppError> {
    serde_json::from_str(json).map_err(|e| AppError::Internal(e.to_string()))
}

fn json<T: serde::Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value).map_err(|e| AppError::Internal(e.to_string()))
}

/// The month of one employee, as it was and as it would be now.
#[derive(Debug, Clone)]
pub struct CorrectionRow {
    pub employee_id: String,
    pub employee_name: String,
    pub monthly_salary: Decimal,
    pub old: Amounts,
    pub new: Amounts,
    pub difference: Amounts,
    pub notices: Vec<PayrollNotice>,
    thirteenth: Decimal,
    details: PayrollLineDetails,
}

/// The screens look for these words.
pub const ALREADY_OPEN: &str = "There is already an open correction for this month";

pub struct PayrollCorrectionService;

impl PayrollCorrectionService {
    pub async fn list(db: &impl ConnectionTrait) -> Result<Vec<payroll_correction::Model>, AppError> {
        PayrollCorrectionRepo::find_all(db).await.map_err(database)
    }

    /// Calculate the month with the data as it is now. The salary is the one of
    /// that month unless another is given. Without an employee, only those whose
    /// month would change.
    pub async fn preview(
        db: &impl ConnectionTrait,
        year: i32,
        month: i32,
        employee_id: Option<&str>,
        monthly_salary: Option<Decimal>,
    ) -> Result<Vec<CorrectionRow>, AppError> {
        if monthly_salary.is_some_and(|s| s < Decimal::ZERO || employee_id.is_none()) {
            return Err(AppError::Validation("A salary is given for one employee and is not negative".into()));
        }
        let run = approved_run(db, year, month).await?;
        let settings = PayrollSettingsService::for_year(db, year).await?;
        let lines = PayrollRunLineRepo::find_by_run(db, &run.id).await.map_err(database)?;
        let lines: HashMap<String, payroll_run_line::Model> =
            lines.into_iter().map(|l| (l.employee_id.clone(), l)).collect();
        let years = years_so_far(db, year, month, &settings).await?;
        let corrections = Self::list(db).await?;
        let later = approved_after(db, year, month).await?;

        let (first, last) = super::payroll_run_service::month_bounds(year, month)?;
        let mut employees = EmployeeRepo::find_employed(db, first, last).await.map_err(database)?;
        // Somebody on the run whose data now says they were not employed.
        for id in lines.keys() {
            if !employees.iter().any(|e| &e.id == id) {
                employees.extend(EmployeeRepo::find_by_id(db, id).await.map_err(database)?);
            }
        }

        let mut rows = vec![];
        for emp in employees {
            if employee_id.is_some_and(|id| id != emp.id) {
                continue;
            }
            let line = lines.get(&emp.id);
            let mine: Vec<_> = corrections
                .iter()
                .filter(|c| c.employee_id == emp.id && c.year == year && c.month == month)
                .collect();
            let mut old = line.map(Amounts::of_line).unwrap_or_default();
            // What an earlier correction settled inside this run is not salary of it.
            let before = match mine.last() {
                Some(latest) => Some(stored::<PayrollLineDetails>(&latest.details)?),
                None => line.and_then(|l| PayrollLineDetails::read(l.details.as_deref())),
            };
            if let Some(details) = line.and_then(|l| PayrollLineDetails::read(l.details.as_deref())) {
                old.payout_amount -= details.corrections.iter().map(|c| c.difference.payout_amount).sum::<Decimal>();
            }
            for correction in &mine {
                old = old.plus(stored(&correction.difference)?);
            }

            let monthly = monthly_salary.map(round2).or_else(|| {
                before.as_ref().map(|d| d.monthly_salary).or(line.map(|l| l.gross_salary))
            });
            let then = as_then(&emp, monthly);
            let fixed = before.as_ref().and_then(|d| d.thirteenth.as_ref()).filter(|t| t.fixed)
                .map(|t| Fixed { amount: t.amount, previous_year: t.previous_year });
            let so_far = years.get(&emp.id).cloned().unwrap_or_default();
            let employed = then.employment_start <= last && then.employment_end.is_none_or(|end| end >= first);
            let (new, details) = if employed {
                let calc = calculate_payroll_line(&then, &settings, run.run_date, &so_far, fixed);
                (Amounts::of_calc(&calc), calc.details)
            } else {
                (Amounts::default(), PayrollLineDetails::default())
            };
            let difference = new.minus(old);
            if difference.is_zero() && employee_id.is_none() {
                continue;
            }
            let thirteenth = details.thirteenth_amount()
                - before.as_ref().map(PayrollLineDetails::thirteenth_amount).unwrap_or_default();
            let notices = notices(year, &difference, &emp, &later);
            rows.push(CorrectionRow {
                employee_name: format!("{} {}", emp.first_name, emp.last_name),
                employee_id: emp.id,
                monthly_salary: details.monthly_salary,
                old, new, difference, notices, thirteenth, details,
            });
        }
        rows.sort_by(|a, b| a.employee_name.cmp(&b.employee_name));
        Ok(rows)
    }

    /// Keep the difference for the next salary. `payout_difference` is what the
    /// user saw, so that nothing else is confirmed.
    #[allow(clippy::too_many_arguments)]
    pub async fn confirm(
        db: &DatabaseConnection,
        year: i32,
        month: i32,
        employee_id: &str,
        monthly_salary: Option<Decimal>,
        payout_difference: Decimal,
        reason: Option<String>,
        user_id: &str,
    ) -> Result<payroll_correction::Model, AppError> {
        let txn = db.begin().await.map_err(database)?;
        PayrollCorrectionRepo::lock(&txn).await.map_err(database)?;
        let open = Self::list(&txn).await?.into_iter().any(|c| {
            c.employee_id == employee_id && c.year == year && c.month == month && c.settled_run_id.is_none()
        });
        if open {
            return Err(AppError::Conflict(ALREADY_OPEN.into()));
        }
        let row = Self::preview(&txn, year, month, Some(employee_id), monthly_salary)
            .await?
            .pop()
            .ok_or_else(|| AppError::NotFound("Employee not found in this month".into()))?;
        if row.difference.is_zero() {
            return Err(AppError::Validation("Nothing differs for this employee".into()));
        }
        if row.difference.payout_amount != round2(payout_difference) {
            return Err(AppError::Conflict("The figures have changed. Look at them again.".into()));
        }
        let model = payroll_correction::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            employee_id: Set(row.employee_id),
            year: Set(year),
            month: Set(month),
            reason: Set(reason.filter(|r| !r.trim().is_empty())),
            old_amounts: Set(json(&row.old)?),
            difference: Set(json(&row.difference)?),
            thirteenth: Set(row.thirteenth),
            details: Set(row.details.write()?),
            settled_run_id: Set(None),
            created_by: Set(user_id.to_string()),
            created_at: Set(Utc::now().naive_utc()),
        };
        let made = PayrollCorrectionRepo::create(&txn, model).await.map_err(database)?;
        txn.commit().await.map_err(database)?;
        Ok(made)
    }

    /// Only while no salary has settled it, and no later correction builds on it.
    pub async fn delete(db: &impl ConnectionTrait, id: &str) -> Result<(), AppError> {
        let all = Self::list(db).await?;
        let found = all.iter().find(|c| c.id == id)
            .ok_or_else(|| AppError::NotFound("Correction not found".into()))?;
        if found.settled_run_id.is_some() {
            return Err(AppError::Conflict("This correction has been paid with a salary. Correct the month again instead.".into()));
        }
        let built_on = all.iter().any(|c| {
            c.employee_id == found.employee_id && c.year == found.year && c.month == found.month
                && c.created_at > found.created_at
        });
        if built_on {
            return Err(AppError::Conflict("Delete the later correction of this month first".into()));
        }
        if !PayrollCorrectionRepo::delete_open(db, id).await.map_err(database)? {
            return Err(AppError::Conflict("This correction has been paid with a salary meanwhile".into()));
        }
        Ok(())
    }
}

/// The employee with the salary of the month in question.
fn as_then(employee: &employee::Model, monthly_salary: Option<Decimal>) -> employee::Model {
    let mut then = employee.clone();
    if let Some(salary) = monthly_salary {
        then.gross_monthly_salary = salary;
        then.employment_percentage = Decimal::from(100);
    }
    then
}

fn is_approved(run: &payroll_run::Model) -> bool {
    run.status == PayrollRunStatus::Approved.as_str() || run.status == PayrollRunStatus::Paid.as_str()
}

async fn approved_run(db: &impl ConnectionTrait, year: i32, month: i32) -> Result<payroll_run::Model, AppError> {
    let runs = PayrollRunRepo::find_all(db).await.map_err(database)?;
    runs.into_iter()
        .find(|r| r.period_year == year && r.period_month == month && is_approved(r))
        .ok_or_else(|| AppError::Validation("Only a month with an approved payroll run can be corrected".into()))
}

async fn approved_after(db: &impl ConnectionTrait, year: i32, month: i32) -> Result<Vec<i32>, AppError> {
    let runs = PayrollRunRepo::find_all(db).await.map_err(database)?;
    let mut later: Vec<i32> = runs.iter()
        .filter(|r| r.period_year == year && r.period_month > month && is_approved(r))
        .map(|r| r.period_month)
        .collect();
    later.sort_unstable();
    Ok(later)
}
