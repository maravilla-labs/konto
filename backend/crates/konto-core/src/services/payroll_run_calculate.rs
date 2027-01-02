//! Calculating the lines of a run that is not approved yet, and checking at
//! approval that they still hold.

use std::collections::HashMap;

use chrono::Utc;
use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::{payroll_run, payroll_run_line};
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, DatabaseTransaction, Set, TransactionTrait};
use uuid::Uuid;

use super::payroll_amounts::Amounts;
use super::payroll_back_pay;
use super::payroll_calculation::PayrollLineCalc;
use super::payroll_basis::{LineBasis, Person};
use super::payroll_debt;
use super::payroll_details::{PayrollLineDetails, PayrollNotice};
use super::payroll_run_inputs::{fixed_thirteenths, years_so_far};
use super::payroll_run_service::{month_bounds, PayrollRunService};
use super::payroll_settings_service::PayrollSettingsService;
use super::payroll_settlement;
use super::payroll_thirteenth::Fixed;

/// The screens look for these words.
pub const STALE: &str = "This run no longer matches the figures it was calculated from. Calculate it again before approving.";

struct Computed {
    employee_id: String,
    calc: PayrollLineCalc,
    basis: LineBasis,
}

/// The lines of a run as they come out now, without storing them.
async fn compute(
    txn: &DatabaseTransaction,
    run: &payroll_run::Model,
    fixed: &HashMap<String, Fixed>,
    change: Option<(&str, Decimal)>,
) -> Result<Vec<Computed>, AppError> {
    let run_id = run.id.as_str();
    let settings = PayrollSettingsService::for_year(txn, run.period_year).await?;

    let (first, last) = month_bounds(run.period_year, run.period_month)?;
    let employees = EmployeeRepo::find_employed(txn, first, last)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    let mut corrections = payroll_settlement::open(txn, &run).await?;
    // Somebody who has left still gets, or owes, a correction.
    let mut employees = employees;
    let mut gone = vec![];
    for id in corrections.keys().filter(|id| !employees.iter().any(|e| &e.id == *id)) {
        gone.extend(EmployeeRepo::find_by_id(txn, id).await.map_err(|e| AppError::Database(e.to_string()))?);
    }
    let without_salary: Vec<String> = gone.iter().map(|e| e.id.clone()).collect();
    employees.extend(gone);

    if employees.is_empty() {
        return Err(AppError::Validation("No active employees found for this month".into()));
    }

    let mut years = years_so_far(txn, run.period_year, run.period_month, &settings).await?;

    let owed = payroll_debt::outstanding(txn).await?;
    let mut set_offs = HashMap::new();
    for line in PayrollRunLineRepo::find_by_run(txn, run_id).await.map_err(|e| AppError::Database(e.to_string()))? {
        let details = PayrollLineDetails::read(line.details.as_deref()).unwrap_or_default();
        set_offs.insert(line.employee_id, details.set_off);
    }
    set_offs.extend(change.map(|(id, amount)| (id.to_string(), amount)));

    let mut computed = vec![];
    for emp in &employees {
        let mut so_far = years.remove(&emp.id).unwrap_or_default();
        so_far.later.clear();
        let fixed = fixed.get(&emp.id).copied();
        let mut mine = corrections.remove(&emp.id).unwrap_or_default();
        // Who has left keeps the contributions of the year earned.
        let mut calc = if without_salary.contains(&emp.id) {
            payroll_settlement::without_salary()
        } else {
            payroll_back_pay::calculate(emp, &settings, run.run_date, &so_far, fixed, &mut mine)
        };
        let taxed = payroll_back_pay::tax_of_payment_month(emp, &mut mine);
        payroll_settlement::attach(&mut calc, mine);
        if taxed {
            calc.details.notices.push(PayrollNotice::new("withholding_back_pay"));
        }
        if let Some(owed) = owed.get(&emp.id) {
            let wanted = set_offs.get(&emp.id).copied().unwrap_or_default();
            payroll_debt::set_off(&mut calc, wanted, *owed);
        }

        let basis = LineBasis { person: Person::of(emp), rates: settings.clone() };
        computed.push(Computed { employee_id: emp.id.clone(), calc, basis });
    }
    Ok(computed)
}

/// Refuse to approve what would come out differently today: an earlier month was
/// approved or corrected since, or data or rates have changed.
pub(super) async fn check_current(
    txn: &DatabaseTransaction,
    run: &payroll_run::Model,
    lines: &[payroll_run_line::Model],
) -> Result<(), AppError> {
    let stale = || AppError::Conflict(STALE.into());
    let fixed = fixed_thirteenths(txn, &run.id).await?;
    let now = compute(txn, run, &fixed, None).await?;
    if now.len() != lines.len() {
        return Err(stale());
    }
    for mine in now {
        let line = lines.iter().find(|l| l.employee_id == mine.employee_id).ok_or_else(stale)?;
        let cents = Amounts::of_line(line).minus(Amounts::of_calc(&mine.calc)).is_zero();
        // Notices are advice and may change without the figures changing.
        let figures = |details: Option<PayrollLineDetails>| details.map(|d| PayrollLineDetails { notices: vec![], ..d });
        let then = figures(PayrollLineDetails::read(line.details.as_deref()));
        if !cents || then != figures(PayrollLineDetails::read(Some(&mine.calc.details.write()?))) {
            return Err(stale());
        }
    }
    Ok(())
}

pub(super) async fn calculate(
    db: &DatabaseConnection,
    run_id: &str,
    fixed: &HashMap<String, Fixed>,
    // Replaces what one employee has set off.
    change: Option<(&str, Decimal)>,
) -> Result<(payroll_run::Model, Vec<payroll_run_line::Model>), AppError> {
    let txn = db.begin().await.map_err(|e| AppError::Database(e.to_string()))?;
    let open = [PayrollRunStatus::Draft.as_str(), PayrollRunStatus::Calculated.as_str()];
    let claimed = PayrollRunRepo::claim(&txn, run_id, &open).await.map_err(|e| AppError::Database(e.to_string()))?;
    let run = PayrollRunService::get(&txn, run_id).await?;
    if !claimed {
        return Err(AppError::Validation(format!(
            "Cannot calculate run with status '{}'", run.status
        )));
    }

    let computed = compute(&txn, &run, fixed, change).await?;

    PayrollRunLineRepo::delete_by_run(&txn, run_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    let now = Utc::now().naive_utc();
    let mut total_gross = Decimal::ZERO;
    let mut total_net = Decimal::ZERO;
    let mut total_employer_cost = Decimal::ZERO;

    for Computed { employee_id, calc, basis } in computed {
        let line = payroll_run_line::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            payroll_run_id: Set(run_id.to_string()),
            employee_id: Set(employee_id),
            gross_salary: Set(calc.gross_salary),
            ahv_employee: Set(calc.ahv_employee),
            ahv_employer: Set(calc.ahv_employer),
            alv_employee: Set(calc.alv_employee),
            alv_employer: Set(calc.alv_employer),
            bvg_employee: Set(calc.bvg_employee),
            bvg_employer: Set(calc.bvg_employer),
            nbu_employee: Set(calc.nbu_employee),
            bu_employer: Set(calc.bu_employer),
            ktg_employee: Set(calc.ktg_employee),
            ktg_employer: Set(calc.ktg_employer),
            fak_employer: Set(calc.fak_employer),
            quellensteuer: Set(calc.quellensteuer),
            child_allowance: Set(calc.child_allowance),
            net_salary: Set(calc.net_salary),
            payout_amount: Set(calc.payout_amount),
            total_employer_cost: Set(calc.total_employer_cost),
            details: Set(Some(calc.details.write()?)),
            basis: Set(Some(serde_json::to_string(&basis).map_err(|e| AppError::Internal(e.to_string()))?)),
            created_at: Set(now),
        };

        PayrollRunLineRepo::create(&txn, line)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        total_gross += calc.gross_salary;
        total_net += calc.payout_amount;
        total_employer_cost += calc.total_employer_cost;
    }

    let mut run_model: payroll_run::ActiveModel = run.into();
    run_model.status = Set(PayrollRunStatus::Calculated.to_string());
    tracing::info!(payroll_run_id = %run_id, action = "calculated", "Payroll run calculated");
    run_model.total_gross = Set(total_gross);
    run_model.total_net = Set(total_net);
    run_model.total_employer_cost = Set(total_employer_cost);
    run_model.updated_at = Set(now);

    let updated = PayrollRunRepo::update(&txn, run_model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    let lines = PayrollRunService::get_lines(&txn, run_id).await?;
    txn.commit().await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok((updated, lines))
}
