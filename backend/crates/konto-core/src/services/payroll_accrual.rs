//! The 13th salary as expense of the month it is earned in (OR Art. 958b): a
//! liability built up month by month and released when it is paid. Contributions,
//! payslips and certificates are not touched, they follow the payment.
//!
//! The liability of a person and year is what was earned, a twelfth of each
//! month's salary, less what was paid of it, with the employer's contributions.

use std::collections::{BTreeMap, HashMap};

use chrono::Utc;
use konto_common::enums::PayrollRunStatus;
use konto_common::error::AppError;
use konto_db::entities::{employee, payroll_run, payroll_run_line, payroll_setting, thirteenth_accrual};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::employee_repo::EmployeeRepo;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use sea_orm::{ActiveModelTrait, DbErr, EntityTrait, Set};
use uuid::Uuid;

use super::account_role::AccountRole;
use super::journal_service::JournalLineInput;
use super::payroll_booking::jl;
use super::payroll_settings_service::PayrollSettingsService;
use super::payroll_thirteenth::{is_paid, round2};
use super::payroll_year::EarlierLine;

const TWELVE: Decimal = Decimal::from_parts(12, 0, 0, false, 0);
/// "Noch nicht bezahlter Aufwand" of the standard chart.
const LIABILITY: i32 = 2300;

/// The 13th salary with the employer's contributions on it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Share {
    pub gross: Decimal,
    pub contributions: Decimal,
}

impl Share {
    pub fn total(&self) -> Decimal {
        self.gross + self.contributions
    }

    fn add(self, other: Self) -> Self {
        Self { gross: self.gross + other.gross, contributions: self.contributions + other.contributions }
    }

    pub(super) fn less(self, other: Self) -> Self {
        Self { gross: self.gross - other.gross, contributions: self.contributions - other.contributions }
    }

    /// Neither part releases more than was booked.
    fn not_below(self, floor: Self) -> Self {
        Self { gross: self.gross.max(floor.gross), contributions: self.contributions.max(floor.contributions) }
    }

    fn not_above(self, ceiling: Self) -> Self {
        Self { gross: self.gross.min(ceiling.gross), contributions: self.contributions.min(ceiling.contributions) }
    }

    fn negative(self) -> Self {
        Self::default().less(self)
    }
}

/// A booking of one person for one year, not yet stored.
#[derive(Debug, Clone)]
pub struct Movement {
    pub employee_id: String,
    pub year: i32,
    pub share: Share,
}

pub(super) fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub(super) async fn liability_account(db: &impl ConnectionTrait) -> Result<String, AppError> {
    let account = AccountRepo::find_by_number(db, LIABILITY).await.map_err(database)?;
    account.map(|a| a.id).ok_or_else(|| {
        AppError::Validation(format!(
            "Booking the 13th salary monthly needs the account {LIABILITY} for unpaid expense. Add it first."
        ))
    })
}

/// The lines of the approved runs of a year, by person, oldest first.
pub(super) async fn approved_lines(
    db: &impl ConnectionTrait,
    year: i32,
) -> Result<HashMap<String, Vec<payroll_run_line::Model>>, AppError> {
    let mut runs = PayrollRunRepo::find_all(db).await.map_err(database)?;
    runs.retain(|r| {
        r.period_year == year
            && (r.status == PayrollRunStatus::Approved.as_str() || r.status == PayrollRunStatus::Paid.as_str())
    });
    runs.sort_by_key(|r| r.period_month);
    let mut lines: HashMap<String, Vec<_>> = HashMap::new();
    for run in runs {
        for line in PayrollRunLineRepo::find_by_run(db, &run.id).await.map_err(database)? {
            lines.entry(line.employee_id.clone()).or_default().push(line);
        }
    }
    Ok(lines)
}

/// What should be booked after these lines.
pub(super) fn owed(
    person: &employee::Model,
    settings: &payroll_setting::Model,
    lines: &[payroll_run_line::Model],
) -> Share {
    if !is_paid(person, settings) {
        return Share::default();
    }
    let (mut salaries, mut weighted, mut paid) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    for line in lines {
        let details = EarlierLine::new(line, settings).details;
        // Without the pension fund: its contributions already count the 13th every month.
        let contributions = line.ahv_employer + line.alv_employer + line.fak_employer
            + line.bu_employer + line.ktg_employer;
        if !line.gross_salary.is_zero() {
            weighted += details.base_salary * contributions / line.gross_salary;
        }
        salaries += details.base_salary;
        paid += details.thirteenth_of_the_year();
    }
    let gross = (round2(salaries / TWELVE) - paid).max(Decimal::ZERO);
    let contributions =
        if salaries.is_zero() { Decimal::ZERO } else { round2(gross * weighted / salaries) };
    Share { gross, contributions }
}

/// What has been booked and not released, by person and year.
pub(super) async fn booked(db: &impl ConnectionTrait) -> Result<BTreeMap<(String, i32), Share>, AppError> {
    let mut booked: BTreeMap<(String, i32), Share> = BTreeMap::new();
    for row in thirteenth_accrual::Entity::find().all(db).await.map_err(database)? {
        let share = Share { gross: row.gross, contributions: row.contributions };
        let entry = booked.entry((row.employee_id, row.year)).or_default();
        *entry = entry.add(share);
    }
    Ok(booked)
}

/// The bookings that go with approving a run.
pub(super) async fn for_run(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
    lines: &[payroll_run_line::Model],
) -> Result<Vec<Movement>, AppError> {
    let settings = PayrollSettingsService::for_year(db, run.period_year).await?;
    let so_far = approved_lines(db, run.period_year).await?;
    let booked = booked(db).await?;
    let mut movements = Vec::new();
    for line in lines {
        let Some(person) = EmployeeRepo::find_by_id(db, &line.employee_id).await.map_err(database)? else {
            continue;
        };
        let of = |year: i32| booked.get(&(person.id.clone(), year)).copied().unwrap_or_default();
        let have = of(run.period_year);
        let mut all = so_far.get(&person.id).cloned().unwrap_or_default();
        let before = owed(&person, &settings, &all);
        all.push(line.clone());
        let after = owed(&person, &settings, &all);
        let change = if settings.thirteenth_accrual {
            // This month's part only; what was never booked is for the catch-up.
            after.less(before).not_below(have.negative())
        } else {
            // Switched off: only release what has since been paid.
            after.less(have).not_above(Share::default())
        };
        let mut add = |year, share: Share| {
            if share != Share::default() {
                movements.push(Movement { employee_id: person.id.clone(), year, share });
            }
        };
        add(run.period_year, change);
        let details = EarlierLine::new(line, &settings).details;
        if details.thirteenth.is_some_and(|t| t.previous_year && !t.amount.is_zero()) {
            add(run.period_year - 1, of(run.period_year - 1).negative());
        }
    }
    Ok(movements)
}

/// Expense against the liability; a release has the sides swapped.
pub(super) async fn journal_lines(
    db: &impl ConnectionTrait,
    movements: &[Movement],
) -> Result<Vec<JournalLineInput>, AppError> {
    let all = movements.iter().fold(Share::default(), |sum, m| sum.add(m.share));
    if all == Share::default() {
        return Ok(vec![]);
    }
    let liability = liability_account(db).await?;
    let zero = Decimal::ZERO;
    let wages = AccountRole::Wages.account(db).await?.id;
    let ahv = AccountRole::CostAhv.account(db).await?.id;
    let lines = [
        jl(&wages, all.gross, zero, "13. Monatslohn Abgrenzung"),
        jl(&ahv, all.contributions, zero, "13. Monatslohn Abgrenzung AG-Beiträge"),
        jl(&liability, zero, all.total(), "13. Monatslohn Abgrenzung"),
    ];
    Ok(lines.into_iter().filter(|l| !l.debit_amount.is_zero() || !l.credit_amount.is_zero()).collect())
}

pub(super) async fn record(
    db: &impl ConnectionTrait,
    movements: &[Movement],
    run_id: Option<&str>,
    journal_entry_id: &str,
) -> Result<(), AppError> {
    for movement in movements {
        thirteenth_accrual::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            employee_id: Set(movement.employee_id.clone()),
            year: Set(movement.year),
            gross: Set(movement.share.gross),
            contributions: Set(movement.share.contributions),
            payroll_run_id: Set(run_id.map(Into::into)),
            journal_entry_id: Set(journal_entry_id.to_string()),
            created_at: Set(Utc::now().naive_utc()),
        }
        .insert(db)
        .await
        .map_err(database)?;
    }
    Ok(())
}
