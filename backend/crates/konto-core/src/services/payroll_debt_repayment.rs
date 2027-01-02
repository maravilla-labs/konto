//! An employee pays back by bank or in cash what a salary left them owing:
//! money account to 1091, and the reminder is gone.

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::payroll_debt_repayment;
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use konto_db::repository::payroll_debt_repayment_repo::PayrollDebtRepaymentRepo;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, DbErr, Set, TransactionTrait};
use uuid::Uuid;

use super::journal_service::JournalService;
use super::payroll_booking::jl;
use super::payroll_debt;
use super::payroll_thirteenth::round2;

const CLEARING: i32 = 1091;

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

/// `account_id` is the ledger account of the bank or cash that received it.
pub async fn repay(
    db: &DatabaseConnection,
    employee_id: &str,
    paid_on: NaiveDate,
    account_id: &str,
    amount: Decimal,
    user_id: &str,
) -> Result<payroll_debt_repayment::Model, AppError> {
    let amount = round2(amount);
    let txn = db.begin().await.map_err(database)?;
    // The only writer from here on, so the same debt is not paid twice.
    PayrollCorrectionRepo::lock(&txn).await.map_err(database)?;
    let owed = payroll_debt::outstanding(&txn).await?.get(employee_id).copied().unwrap_or_default();
    if amount <= Decimal::ZERO || amount > owed {
        return Err(AppError::Validation("At most what is still owed can be paid back".into()));
    }
    let employee = EmployeeRepo::find_by_id(&txn, employee_id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Employee not found".into()))?;
    let clearing = AccountRepo::find_by_number(&txn, CLEARING)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::Validation("Add account 1091 (payroll clearing) first.".into()))?;
    // Bank and cash are the accounts 1000 to 1029 of the Swiss chart.
    let money = AccountRepo::find_by_id(&txn, account_id).await.map_err(database)?;
    if !money.is_some_and(|a| (1000..1060).contains(&a.number)) {
        return Err(AppError::Validation("Choose the bank or cash account that received the money".into()));
    }
    let name = format!("{} {}", employee.first_name, employee.last_name);
    let (entry, _) = JournalService::create(
        &txn,
        paid_on,
        &format!("Repaid by {name}"),
        Some("PAYROLL-REPAID".into()),
        None,
        None,
        Some(user_id.to_string()),
        vec![
            jl(account_id, amount, Decimal::ZERO, "Rückzahlung"),
            jl(&clearing.id, Decimal::ZERO, amount, "Forderung an Mitarbeitende"),
        ],
    )
    .await?;
    JournalService::post_entry(&txn, &entry.id).await?;
    let model = payroll_debt_repayment::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        employee_id: Set(employee_id.to_string()),
        paid_on: Set(paid_on),
        amount: Set(amount),
        journal_entry_id: Set(entry.id),
        created_by: Set(user_id.to_string()),
        created_at: Set(Utc::now().naive_utc()),
    };
    let made = PayrollDebtRepaymentRepo::create(&txn, model).await.map_err(database)?;
    txn.commit().await.map_err(database)?;
    Ok(made)
}
