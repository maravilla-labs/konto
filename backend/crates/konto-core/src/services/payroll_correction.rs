//! Calculating an approved month again (TD-112). The approved run stays; the
//! difference is settled with a later salary.

use std::collections::HashMap;

use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::{payroll_correction, payroll_run_line};
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use sea_orm::{DatabaseConnection, TransactionTrait, DbErr, Set};
use uuid::Uuid;

use super::payroll_amounts::Amounts;
use super::payroll_basis::{rate_text, Change, LineBasis, Person, GROUPS};
use super::payroll_calculation::calculate_payroll_line;
use super::payroll_correction_notices::notices;
use super::payroll_correction_runs::{approved_after, approved_run, keep_back_pay};
use super::payroll_correction_payment::{payment, Payment};
use super::payroll_details::{PayrollLineDetails, PayrollNotice, SettledCorrection};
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
    /// What the difference comes to in the salary that settles it.
    pub payment: Option<Payment>,
    /// What differs from how the month was calculated.
    pub changes: Vec<Change>,
    /// Set for a run from before Konto kept its rates: the rates used here.
    pub rates_to_confirm: Option<String>,
    basis: LineBasis,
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

    /// Calculate the month with the rates and the data it was calculated with,
    /// except what `today` names. Leave and employment dates are those entered
    /// now. Without an employee, only those whose month would change.
    pub async fn preview(
        db: &impl ConnectionTrait,
        year: i32,
        month: i32,
        employee_id: Option<&str>,
        monthly_salary: Option<Decimal>,
        today: &[String],
    ) -> Result<Vec<CorrectionRow>, AppError> {
        if today.iter().any(|g| !GROUPS.contains(&g.as_str())) {
            return Err(AppError::Validation(format!("Only {} can be taken from today", GROUPS.join(", "))));
        }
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
            // What an earlier correction settled inside this run is not salary of
            // it, and what was set off for an old debt still was.
            let before = match mine.last() {
                Some(latest) => Some(stored::<PayrollLineDetails>(&latest.details)?),
                None => line.and_then(|l| PayrollLineDetails::read(l.details.as_deref())),
            };
            if let Some(details) = line.and_then(|l| PayrollLineDetails::read(l.details.as_deref())) {
                old.payout_amount -= details.corrections.iter().map(|c| c.difference.payout_amount).sum::<Decimal>();
                old.payout_amount += details.set_off;
            }
            for correction in &mine {
                old = old.plus(stored(&correction.difference)?);
            }

            let kept = match mine.last() {
                Some(latest) => LineBasis::read(Some(&latest.basis)),
                None => line.and_then(|l| LineBasis::read(l.basis.as_deref())),
            };
            // Somebody who was not on the run: today's data and the rates of the year.
            let unknown = kept.is_none();
            let known = kept.unwrap_or_else(|| match line {
                Some(line) => LineBasis::derived(line, &emp, &settings),
                None => LineBasis { person: Person::of(&emp), rates: settings.clone() },
            });
            let (mut then, mut basis) = known.for_correction(&emp, &settings, today);
            if let Some(salary) = monthly_salary.map(round2) {
                then.gross_monthly_salary = salary;
                then.employment_percentage = Decimal::from(100);
                basis.person = Person::of(&then);
            }
            let mut changes = known.changes(&emp, &settings, today);
            let fixed = before.as_ref().and_then(|d| d.thirteenth.as_ref()).filter(|t| t.fixed)
                .map(|t| Fixed { amount: t.amount, previous_year: t.previous_year });
            // A month from before lines had details: all of the gross was salary.
            let fixed = fixed.or_else(|| {
                let old_line = before.is_none() && line.is_some();
                old_line.then_some(Fixed { amount: Decimal::ZERO, previous_year: false })
            });
            let so_far = years.get(&emp.id).cloned().unwrap_or_default();
            let employed = then.employment_start <= last && then.employment_end.is_none_or(|end| end >= first);
            let (new, details) = if employed {
                let mut calc = calculate_payroll_line(&then, &basis.rates, run.run_date, &so_far, fixed);
                keep_back_pay(&mut calc, before.as_ref(), &then, &basis, &run, &so_far, fixed);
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
            let paid_before = before.as_ref().map(|d| (d.paid_days, d.month_days));
            if let Some((days, of)) = paid_before.filter(|p| employed && *p != (details.paid_days, details.month_days)) {
                changes.push(Change {
                    code: "days".into(),
                    field: None,
                    then: format!("{days}/{of}"),
                    now: format!("{}/{}", details.paid_days, details.month_days),
                    applied: true,
                });
            }
            let corrected: Vec<String> = corrections
                .iter()
                .filter(|c| c.employee_id == emp.id && c.year == year && c.month < month)
                .filter(|c| run.approved_at.is_some_and(|at| c.created_at > at))
                .map(|c| format!("{:02}", c.month))
                .collect();
            if !corrected.is_empty() && !difference.is_zero() {
                changes.push(Change {
                    code: "earlier_months".into(),
                    field: None,
                    then: "–".into(),
                    now: corrected.join(", "),
                    applied: true,
                });
            }
            let payment = if difference.is_zero() {
                None
            } else {
                let settled = SettledCorrection {
                    id: String::new(),
                    year,
                    month,
                    difference,
                    thirteenth,
                    withholding_rate: basis.person.withholding_rate(),
                };
                payment(db, &emp, settled).await?
            };
            let notices = notices(year, &difference, &emp, &later);
            rows.push(CorrectionRow {
                employee_name: format!("{} {}", emp.first_name, emp.last_name),
                employee_id: emp.id,
                monthly_salary: details.monthly_salary,
                old, new, difference, payment, notices, thirteenth, details, changes,
                rates_to_confirm: unknown.then(|| rate_text(&basis.rates)),
                basis,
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
        today: &[String],
        rates_confirmed: bool,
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
        let row = Self::preview(&txn, year, month, Some(employee_id), monthly_salary, today)
            .await?
            .pop()
            .ok_or_else(|| AppError::NotFound("Employee not found in this month".into()))?;
        if row.difference.is_zero() {
            return Err(AppError::Validation("Nothing differs for this employee".into()));
        }
        if row.difference.payout_amount != round2(payout_difference) {
            return Err(AppError::Conflict("The figures have changed. Look at them again.".into()));
        }
        if row.rates_to_confirm.is_some() && !rates_confirmed {
            return Err(AppError::Validation("Confirm the rates that applied in this month".into()));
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
            basis: Set(json(&row.basis)?),
            settled_run_id: Set(None),
            journal_entry_id: Set(None),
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
