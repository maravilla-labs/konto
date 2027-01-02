//! Approving a run: the salary entry, the 13th salary, corrections, what
//! employees owe and the status change in one transaction.

use std::collections::HashMap;

use chrono::Utc;
use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::payroll_run;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr, Set, TransactionTrait};

use super::journal_service::JournalService;
use super::payroll_accrual;
use super::payroll_booking::{self, Entry};
use super::payroll_debt;
use super::payroll_run_calculate;
use super::payroll_run_service::PayrollRunService;
use super::payroll_settlement;

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

/// Dropping the transaction on the way out with an error undoes everything.
pub(super) async fn approve(
    db: &DatabaseConnection,
    run_id: &str,
    user_id: &str,
) -> Result<payroll_run::Model, AppError> {
    let txn = db.begin().await.map_err(database)?;
    // A second approval waits here and then finds the run approved.
    let calculated = [PayrollRunStatus::Calculated.as_str()];
    let claimed = PayrollRunRepo::claim(&txn, run_id, &calculated).await.map_err(database)?;
    let run = PayrollRunService::get(&txn, run_id).await?;
    if !claimed {
        return Err(AppError::Validation(format!(
            "Cannot approve run with status '{}'. Must be 'calculated'.", run.status
        )));
    }
    let lines = PayrollRunLineRepo::find_by_run(&txn, run_id).await.map_err(database)?;
    if lines.is_empty() {
        return Err(AppError::Validation("No payroll lines to approve".into()));
    }

    // Everything is looked up and checked before the first entry.
    let split = payroll_settlement::split(&lines);
    payroll_settlement::check_open(&txn, &split.ids).await?;
    payroll_debt::check(&txn, &lines).await?;
    payroll_run_calculate::check_current(&txn, &run, &lines).await?;
    let accrued = payroll_accrual::for_run(&txn, &run, &lines).await?;
    let mut salary = payroll_booking::lines(&txn, &run, &split.salary).await?;
    salary.extend(payroll_accrual::journal_lines(&txn, &accrued).await?);
    let corrections = payroll_booking::corrections(&txn, &run, &split).await?;

    // Everybody on unpaid leave: the run has no salary to book.
    let entry_id = if salary.is_empty() {
        None
    } else {
        let entry = Entry {
            corrects: None,
            description: format!("Payroll {}/{}", run.period_month, run.period_year),
            reference: format!("PAYROLL-{:02}/{}", run.period_month, run.period_year),
            lines: salary,
        };
        let id = post(&txn, &run, entry, user_id).await?;
        payroll_accrual::record(&txn, &accrued, Some(run_id), &id).await?;
        Some(id)
    };
    let mut booked = HashMap::new();
    for entry in corrections {
        let month = entry.corrects;
        booked.insert(month, post(&txn, &run, entry, user_id).await?);
    }
    for (id, month) in &split.ids {
        let entry = booked.get(&Some(*month)).map(String::as_str);
        if !PayrollCorrectionRepo::settle(&txn, id, run_id, entry).await.map_err(database)? {
            return Err(AppError::Conflict("A correction in this run has been settled. Calculate the run again.".into()));
        }
    }

    let now = Utc::now().naive_utc();
    let mut model: payroll_run::ActiveModel = run.into();
    model.status = Set(PayrollRunStatus::Approved.to_string());
    model.approved_by = Set(Some(user_id.to_string()));
    model.approved_at = Set(Some(now));
    model.journal_entry_id = Set(entry_id);
    model.updated_at = Set(now);
    let approved = PayrollRunRepo::update(&txn, model).await.map_err(database)?;
    txn.commit().await.map_err(database)?;
    tracing::info!(payroll_run_id = %run_id, action = "approved", "Payroll run approved");
    Ok(approved)
}

async fn post(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
    entry: Entry,
    user_id: &str,
) -> Result<String, AppError> {
    let (created, _) = JournalService::create(
        db,
        run.run_date,
        &entry.description,
        Some(entry.reference),
        None,
        None,
        Some(user_id.to_string()),
        entry.lines,
    )
    .await?;
    JournalService::post_entry(db, &created.id).await?;
    Ok(created.id)
}
