//! What employees owe the company, because a salary did not cover the
//! deductions, and setting it off against a later salary (account 1091).

use std::collections::HashMap;

use konto_common::enums::{JournalStatus, PayrollRunStatus};
use konto_common::error::AppError;
use konto_db::entities::payroll_run_line;
use konto_db::repository::journal_repo::JournalRepo;
use konto_db::repository::payroll_debt_repayment_repo::PayrollDebtRepaymentRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use sea_orm::{DbErr};

use super::payroll_calculation::PayrollLineCalc;
use super::payroll_details::{PayrollLineDetails, PayrollNotice};

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

/// What each employee still owes after the approved runs.
pub async fn outstanding(db: &impl ConnectionTrait) -> Result<HashMap<String, Decimal>, AppError> {
    let mut owed: HashMap<String, Decimal> = HashMap::new();
    for run in PayrollRunRepo::find_all(db).await.map_err(database)? {
        if run.status != PayrollRunStatus::Approved.as_str() && run.status != PayrollRunStatus::Paid.as_str() {
            continue;
        }
        for line in PayrollRunLineRepo::find_by_run(db, &run.id).await.map_err(database)? {
            let set_off = PayrollLineDetails::read(line.details.as_deref()).map(|d| d.set_off).unwrap_or_default();
            let change = (-line.payout_amount).max(Decimal::ZERO) - set_off;
            if !change.is_zero() {
                *owed.entry(line.employee_id).or_default() += change;
            }
        }
    }
    // Paid back by bank or in cash, unless that booking was reversed.
    for paid in PayrollDebtRepaymentRepo::find_all(db).await.map_err(database)? {
        let entry = JournalRepo::find_entry_by_id(db, &paid.journal_entry_id).await.map_err(database)?;
        if entry.is_some_and(|e| e.status == JournalStatus::Posted.as_str()) {
            *owed.entry(paid.employee_id).or_default() -= paid.amount;
        }
    }
    owed.retain(|_, amount| *amount > Decimal::ZERO);
    Ok(owed)
}

/// Take `wanted` off the pay, at most what is owed and what is paid, and say
/// what stays owed.
pub fn set_off(calc: &mut PayrollLineCalc, wanted: Decimal, owed: Decimal) {
    let amount = wanted.min(owed).min(calc.payout_amount).max(Decimal::ZERO);
    calc.payout_amount -= amount;
    calc.details.set_off = amount;
    if owed > amount {
        let amount = Some(owed - amount);
        calc.details.notices.push(PayrollNotice { amount, ..PayrollNotice::new("still_owed") });
    }
}

/// A run is approved only if what it sets off is still owed.
pub async fn check(db: &impl ConnectionTrait, lines: &[payroll_run_line::Model]) -> Result<(), AppError> {
    let owed = outstanding(db).await?;
    for line in lines {
        let set_off = PayrollLineDetails::read(line.details.as_deref()).map(|d| d.set_off).unwrap_or_default();
        if set_off > owed.get(&line.employee_id).copied().unwrap_or_default() {
            return Err(AppError::Conflict("What is owed has changed. Calculate the run again.".into()));
        }
    }
    Ok(())
}

/// At most what is owed and what the line pays can be taken off.
pub async fn check_amount(
    db: &impl ConnectionTrait,
    line: &payroll_run_line::Model,
    amount: Decimal,
) -> Result<(), AppError> {
    let taken = PayrollLineDetails::read(line.details.as_deref()).map(|d| d.set_off).unwrap_or_default();
    let owed = outstanding(db).await?.get(&line.employee_id).copied().unwrap_or_default();
    if amount < Decimal::ZERO || amount > owed || amount > line.payout_amount + taken {
        return Err(AppError::Validation("At most what is owed and what is paid out can be set off".into()));
    }
    Ok(())
}
