//! Settling open corrections with the salary of a run.

use std::collections::{BTreeMap, HashMap};

use konto_common::error::AppError;
use konto_db::entities::{payroll_correction, payroll_run, payroll_run_line};
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use sea_orm::{DbErr};

use super::payroll_basis::LineBasis;
use super::payroll_calculation::PayrollLineCalc;
use super::payroll_details::{PayrollLineDetails, PayrollNotice, SettledCorrection};

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

/// Open corrections of months before the run, by employee.
pub async fn open(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
) -> Result<HashMap<String, Vec<SettledCorrection>>, AppError> {
    let mut open: HashMap<String, Vec<SettledCorrection>> = HashMap::new();
    for c in PayrollCorrectionRepo::find_all(db).await.map_err(database)? {
        if c.settled_run_id.is_none() && (c.year, c.month) < (run.period_year, run.period_month) {
            open.entry(c.employee_id.clone()).or_default().push(settled(&c)?);
        }
    }
    Ok(open)
}

fn settled(c: &payroll_correction::Model) -> Result<SettledCorrection, AppError> {
    Ok(SettledCorrection {
        id: c.id.clone(),
        year: c.year,
        month: c.month,
        difference: serde_json::from_str(&c.difference).map_err(|e| AppError::Internal(e.to_string()))?,
        thirteenth: c.thirteenth,
        withholding_rate: LineBasis::read(Some(&c.basis)).and_then(|b| b.person.withholding_rate()),
    })
}

/// Pay the differences with this line.
pub fn attach(calc: &mut PayrollLineCalc, corrections: Vec<SettledCorrection>) {
    if corrections.is_empty() {
        return;
    }
    let sum: Decimal = corrections.iter().map(|c| c.difference.payout_amount).sum();
    calc.payout_amount += sum;
    let amount = Some(sum);
    calc.details.notices.push(PayrollNotice { amount, ..PayrollNotice::new("correction_included") });
    calc.details.corrections = corrections;
    calc.details.notices.retain(|n| n.code != "employee_owes");
    if calc.payout_amount < Decimal::ZERO {
        let amount = Some(-calc.payout_amount);
        calc.details.notices.push(PayrollNotice { amount, ..PayrollNotice::new("employee_owes") });
    }
}

/// The line of somebody who is not employed in the month of the run.
pub fn without_salary() -> PayrollLineCalc {
    let zero = Decimal::ZERO;
    PayrollLineCalc {
        gross_salary: zero, ahv_employee: zero, ahv_employer: zero, alv_employee: zero,
        alv_employer: zero, bvg_employee: zero, bvg_employer: zero, nbu_employee: zero,
        bu_employer: zero, ktg_employee: zero, ktg_employer: zero, fak_employer: zero,
        quellensteuer: zero, child_allowance: zero, net_salary: zero, payout_amount: zero,
        total_employer_cost: zero,
        details: PayrollLineDetails { correction_only: true, ..Default::default() },
    }
}

fn of_line(line: &payroll_run_line::Model) -> Vec<SettledCorrection> {
    PayrollLineDetails::read(line.details.as_deref()).map(|d| d.corrections).unwrap_or_default()
}

/// What a run settles: the salary of each line without its corrections, the
/// corrections as lines of their own by corrected month, and the ids.
pub struct Split {
    pub salary: Vec<payroll_run_line::Model>,
    pub months: BTreeMap<(i32, i32), Vec<payroll_run_line::Model>>,
    /// Owed by employees over what the salary bookings alone would say.
    pub owed: Decimal,
    /// Settled corrections, each with the month it corrects.
    pub ids: Vec<(String, (i32, i32))>,
}

pub fn split(lines: &[payroll_run_line::Model]) -> Split {
    let mut split = Split { salary: vec![], months: BTreeMap::new(), owed: Decimal::ZERO, ids: vec![] };
    for line in lines {
        let mut salary = line.clone();
        for correction in of_line(line) {
            salary.payout_amount -= correction.difference.payout_amount;
            let mut own = line.clone();
            correction.difference.write_to(&mut own);
            split.months.entry((correction.year, correction.month)).or_default().push(own);
            split.ids.push((correction.id, (correction.year, correction.month)));
        }
        split.owed += (-line.payout_amount).max(Decimal::ZERO) - (-salary.payout_amount).max(Decimal::ZERO);
        split.salary.push(salary);
    }
    split
}

/// A run is approved only with the corrections that are still open.
pub async fn check_open(db: &impl ConnectionTrait, ids: &[(String, (i32, i32))]) -> Result<(), AppError> {
    for (id, _) in ids {
        let found = PayrollCorrectionRepo::find_by_id(db, id).await.map_err(database)?;
        if found.is_none_or(|c| c.settled_run_id.is_some()) {
            return Err(AppError::Conflict("A correction in this run has changed. Calculate the run again.".into()));
        }
    }
    Ok(())
}
