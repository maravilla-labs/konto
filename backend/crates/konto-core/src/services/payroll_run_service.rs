
use chrono::{Months, NaiveDate, Utc};
use konto_common::error::AppError;
use konto_common::enums::PayrollRunStatus;
use konto_db::entities::{payroll_run, payroll_run_line};
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, TransactionTrait};
use sea_orm::{DatabaseConnection, Set};
use uuid::Uuid;

use super::employee_service::EmployeeService;
use super::payroll_debt;
use super::payroll_run_approve;
use super::payroll_run_calculate;
use super::payroll_run_inputs::fixed_thirteenths;
use super::payroll_settings_service::PayrollSettingsService;
use super::payroll_thirteenth::Fixed;

/// Text of the line that takes the salaries from the bank.
pub(super) const PAYOUT_LINE: &str = "Lohnauszahlung";

pub struct PayrollRunService;

impl PayrollRunService {
    /// Runs with a payslip for the employee record linked to this user, newest
    /// first, with the employee id. Runs that are not approved are left out:
    /// their figures can still change.
    pub async fn payslips_of_user(
        db: &DatabaseConnection,
        user_id: &str,
    ) -> Result<Vec<(payroll_run::Model, String)>, AppError> {
        let lines = PayrollRunLineRepo::find_by_user(db, user_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut payslips = Vec::new();
        for line in lines {
            let run = Self::get(db, &line.payroll_run_id).await?;
            if run.status == PayrollRunStatus::Approved.as_str()
                || run.status == PayrollRunStatus::Paid.as_str()
            {
                payslips.push((run, line.employee_id));
            }
        }
        payslips.sort_by_key(|(run, _)| std::cmp::Reverse((run.period_year, run.period_month)));
        Ok(payslips)
    }

    pub async fn list(
        db: &DatabaseConnection,
    ) -> Result<Vec<payroll_run::Model>, AppError> {
        PayrollRunRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn get(
        db: &impl ConnectionTrait,
        id: &str,
    ) -> Result<payroll_run::Model, AppError> {
        PayrollRunRepo::find_by_id(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Payroll run not found".into()))
    }

    pub async fn get_lines(
        db: &impl ConnectionTrait,
        run_id: &str,
    ) -> Result<Vec<payroll_run_line::Model>, AppError> {
        PayrollRunLineRepo::find_by_run(db, run_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn get_with_lines(
        db: &DatabaseConnection,
        id: &str,
    ) -> Result<(payroll_run::Model, Vec<payroll_run_line::Model>), AppError> {
        let run = Self::get(db, id).await?;
        let lines = Self::get_lines(db, id).await?;
        Ok((run, lines))
    }

    pub async fn create(
        db: &DatabaseConnection,
        month: i32,
        year: i32,
    ) -> Result<payroll_run::Model, AppError> {
        if !(1..=12).contains(&month) {
            return Err(AppError::Validation("Month must be 1-12".into()));
        }
        if year < 2000 {
            return Err(AppError::Validation("Invalid year".into()));
        }

        PayrollSettingsService::for_year(db, year).await?;

        if PayrollRunRepo::find_by_period(db, month, year)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .is_some()
        {
            return Err(AppError::Conflict(format!(
                "Payroll run already exists for {month}/{year}"
            )));
        }

        let now = Utc::now().naive_utc();
        let run_date = NaiveDate::from_ymd_opt(year, month as u32, 25)
            .or_else(|| NaiveDate::from_ymd_opt(year, month as u32, 1))
            .ok_or_else(|| AppError::Validation(format!("Invalid date: {year}-{month}-25")))?;

        let model = payroll_run::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            period_month: Set(month),
            period_year: Set(year),
            status: Set(PayrollRunStatus::Draft.to_string()),
            run_date: Set(run_date),
            approved_by: Set(None),
            approved_at: Set(None),
            paid_at: Set(None),
            journal_entry_id: Set(None),
            payment_file_generated: Set(false),
            total_gross: Set(Decimal::ZERO),
            total_net: Set(Decimal::ZERO),
            total_employer_cost: Set(Decimal::ZERO),
            created_at: Set(now),
            updated_at: Set(now),
        };

        PayrollRunRepo::create(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn calculate(
        db: &DatabaseConnection,
        run_id: &str,
    ) -> Result<(payroll_run::Model, Vec<payroll_run_line::Model>), AppError> {
        let fixed = fixed_thirteenths(db, run_id).await?;
        payroll_run_calculate::calculate(db, run_id, &fixed, None).await
    }

    /// Set the 13th salary of one employee in this run by hand, or go back to the
    /// calculated amount with `None`. Calculates the run again.
    pub async fn set_thirteenth(
        db: &DatabaseConnection,
        run_id: &str,
        employee_id: &str,
        by_hand: Option<Fixed>,
    ) -> Result<(payroll_run::Model, Vec<payroll_run_line::Model>), AppError> {
        let amount = by_hand.map(|f| f.amount);
        if amount.is_some_and(|a| a < Decimal::ZERO) {
            return Err(AppError::Validation("The 13th salary cannot be negative".into()));
        }
        let lines = Self::get_lines(db, run_id).await?;
        if !lines.iter().any(|l| l.employee_id == employee_id) {
            return Err(AppError::NotFound("This employee is not in the calculated run".into()));
        }
        if amount.is_some() && !EmployeeService::get(db, employee_id).await?.annual_salary_13th {
            return Err(AppError::Validation("This employee has no 13th salary".into()));
        }
        let mut fixed = fixed_thirteenths(db, run_id).await?;
        fixed.remove(employee_id);
        fixed.extend(by_hand.map(|f| (employee_id.to_string(), f)));
        payroll_run_calculate::calculate(db, run_id, &fixed, None).await
    }

    /// Set off what is owed, or part of it, and calculate again. `None`: nothing.
    pub async fn set_off(
        db: &DatabaseConnection,
        run_id: &str,
        employee_id: &str,
        amount: Option<Decimal>,
    ) -> Result<(payroll_run::Model, Vec<payroll_run_line::Model>), AppError> {
        let amount = amount.unwrap_or_default().round_dp(2);
        let lines = Self::get_lines(db, run_id).await?;
        let line = lines.iter().find(|l| l.employee_id == employee_id)
            .ok_or_else(|| AppError::NotFound("This employee is not in the calculated run".into()))?;
        payroll_debt::check_amount(db, line, amount).await?;
        let fixed = fixed_thirteenths(db, run_id).await?;
        payroll_run_calculate::calculate(db, run_id, &fixed, Some((employee_id, amount))).await
    }

    /// Books the run and settles what it pays, all or nothing.
    pub async fn approve(
        db: &DatabaseConnection,
        run_id: &str,
        user_id: &str,
    ) -> Result<payroll_run::Model, AppError> {
        payroll_run_approve::approve(db, run_id, user_id).await
    }

    pub async fn mark_paid(
        db: &DatabaseConnection,
        run_id: &str,
    ) -> Result<payroll_run::Model, AppError> {
        let run = Self::get(db, run_id).await?;
        if run.status != PayrollRunStatus::Approved.as_str() {
            return Err(AppError::Validation(format!(
                "Cannot mark as paid with status '{}'. Must be 'approved'.", run.status
            )));
        }

        let now = Utc::now().naive_utc();
        let mut run_model: payroll_run::ActiveModel = run.into();
        run_model.status = Set(PayrollRunStatus::Paid.to_string());
        tracing::info!(payroll_run_id = %run_id, action = "paid", "Payroll run paid");
        run_model.paid_at = Set(Some(now));
        run_model.updated_at = Set(now);

        PayrollRunRepo::update(db, run_model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn delete(
        db: &DatabaseConnection,
        run_id: &str,
    ) -> Result<(), AppError> {
        // Not while somebody else approves it.
        let txn = db.begin().await.map_err(|e| AppError::Database(e.to_string()))?;
        let open = [PayrollRunStatus::Draft.as_str(), PayrollRunStatus::Calculated.as_str()];
        let claimed = PayrollRunRepo::claim(&txn, run_id, &open).await.map_err(|e| AppError::Database(e.to_string()))?;
        Self::get(&txn, run_id).await?;
        if !claimed {
            return Err(AppError::Validation(
                "Only draft or calculated payroll runs can be deleted".into(),
            ));
        }

        PayrollRunRepo::delete(&txn, run_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        txn.commit().await.map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }
}

pub(super) fn month_bounds(year: i32, month: i32) -> Result<(NaiveDate, NaiveDate), AppError> {
    let first = u32::try_from(month).ok().and_then(|m| NaiveDate::from_ymd_opt(year, m, 1));
    first
        .and_then(|f| Some((f, f.checked_add_months(Months::new(1))?.pred_opt()?)))
        .ok_or_else(|| AppError::Validation(format!("Invalid period: {month}/{year}")))
}
