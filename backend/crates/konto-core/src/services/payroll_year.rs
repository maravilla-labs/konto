//! What an employee was paid in the earlier months of a year. Ceilings, the
//! allowance after the reference age and the 13th salary count for the year.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use konto_db::entities::{employee, employee_leave, payroll_run_line, payroll_setting};
use rust_decimal::Decimal;

use super::payroll_bvg::calendar_age;
use super::payroll_days::{month_start, past_reference_age, MonthPart};
use super::payroll_details::{InsuredSalary, PayrollLineDetails};
use super::payroll_leave::{month_with_leave, LeaveMonth};
use super::payroll_thirteenth::in_proportion;

const TWELVE: Decimal = Decimal::from_parts(12, 0, 0, false, 0);

/// The line of one earlier month.
#[derive(Debug, Clone, Default)]
pub struct EarlierLine {
    pub details: PayrollLineDetails,
    /// Calculated before lines had details.
    pub without_details: bool,
}

impl EarlierLine {
    pub fn new(line: &payroll_run_line::Model, settings: &payroll_setting::Model) -> Self {
        if let Some(details) = PayrollLineDetails::read(line.details.as_deref()) {
            return Self { details, without_details: false };
        }
        // Such a line was always a whole month, with a ceiling of its own.
        let insured = |contribution: Decimal, ceiling: Decimal| {
            if contribution.is_zero() {
                return InsuredSalary::default();
            }
            let limit = ceiling / TWELVE;
            InsuredSalary { salary: line.gross_salary, days: 30, limit, basis: line.gross_salary.min(limit) }
        };
        let details = PayrollLineDetails {
            monthly_salary: line.gross_salary,
            base_salary: line.gross_salary,
            paid_days: 30,
            month_days: 30,
            insured_days: 30,
            alv: insured(line.alv_employee, settings.alv_salary_cap),
            uvg: insured(line.nbu_employee + line.bu_employer, settings.uvg_max_salary),
            ..Default::default()
        };
        Self { details, without_details: true }
    }
}

impl EarlierLine {
    /// Salary with the 13th, without child allowances.
    pub fn line_salary(&self) -> Decimal {
        self.details.base_salary + self.details.thirteenth_amount()
    }
}

/// Approved lines of the earlier months, by month.
#[derive(Debug, Clone, Default)]
pub struct YearSoFar {
    pub lines: BTreeMap<i32, EarlierLine>,
    /// Approved later months. Only a correction sets them: its month then settles
    /// the ceilings for the whole year, as no later salary may follow.
    pub later: BTreeMap<i32, EarlierLine>,
    /// All unpaid leave of the employee, of any year.
    pub leaves: Vec<employee_leave::Model>,
    /// Salary of earlier years paid with this month, which counts for the
    /// contributions of this year (BSV, WBB no. 2039).
    pub back_pay: Decimal,
}

impl YearSoFar {
    /// The paid part of a month without an approved run, and its unpaid leave.
    pub fn part(
        &self,
        employee: &employee::Model,
        settings: &payroll_setting::Model,
        first: NaiveDate,
    ) -> Option<(MonthPart, LeaveMonth)> {
        month_with_leave(first, employee, settings, &self.leaves)
    }

    /// Where month `of` belongs when `month` is calculated.
    pub(super) fn months(&mut self, of: i32, month: i32) -> &mut BTreeMap<i32, EarlierLine> {
        if of < month { &mut self.lines } else { &mut self.later }
    }

    /// Part months and 13th salaries make the ceilings count for the year.
    pub fn has_special_month(&self) -> bool {
        self.lines.values().any(|l| !l.details.is_ordinary())
    }

    /// Months of employment in this year before `on` without an approved run.
    pub fn missing_months(&self, employee: &employee::Model, on: NaiveDate) -> Vec<i32> {
        let start = employee.employment_start;
        let first = if start.year() == on.year() { start.month() as i32 } else { 1 };
        (first..on.month() as i32).filter(|month| !self.lines.contains_key(month)).collect()
    }

    /// The same year with the usual salary in missing months, for the ceilings. A
    /// company that starts with Konto during the year paid them elsewhere.
    pub fn with_usual_months(
        &self,
        employee: &employee::Model,
        settings: &payroll_setting::Model,
        on: NaiveDate,
        monthly_salary: Decimal,
    ) -> Self {
        let mut year = self.clone();
        for month in self.missing_months(employee, on) {
            let part = month_start(on.year(), month).and_then(|first| {
                Some((first, self.part(employee, settings, first)?.0))
            });
            let Some((first, part)) = part else { continue };
            let salary = in_proportion(monthly_salary, part.paid, part.of);
            let usual = |applies: bool, ceiling: Decimal| {
                if !applies {
                    return InsuredSalary::default();
                }
                let limit = ceiling * Decimal::from(part.insured) / Decimal::from(360);
                InsuredSalary { salary, days: part.insured, limit, basis: salary.min(limit) }
            };
            let born = employee.date_of_birth;
            let alv = calendar_age(born, on) >= 18 && !past_reference_age(born, employee.sex.as_deref(), first);
            let details = PayrollLineDetails {
                alv: usual(alv, settings.alv_salary_cap),
                uvg: usual(employee.uvg_insured, settings.uvg_max_salary),
                ..Default::default()
            };
            year.lines.insert(month, EarlierLine { details, without_details: false });
        }
        year
    }

    /// Insured salary of this month. Usually up to a twelfth of the ceiling. When
    /// `for_year`, up to what the days so far allow, less what was insured already
    /// (Art. 3 AVIG, Art. 2 AVIV, Art. 115 para. 3 UVV).
    pub fn insure(
        &self,
        salary: Decimal,
        days: i32,
        ceiling: Decimal,
        for_year: bool,
        of: impl Fn(&PayrollLineDetails) -> &InsuredSalary,
    ) -> InsuredSalary {
        if !for_year {
            let limit = ceiling / TWELVE;
            let basis = if salary * TWELVE > ceiling { limit } else { salary };
            return InsuredSalary { salary, days, limit, basis };
        }
        let (mut salaries, mut all_days, mut insured) = (salary, days, Decimal::ZERO);
        for line in self.lines.values().chain(self.later.values()) {
            let earlier = of(&line.details);
            salaries += earlier.salary;
            all_days += earlier.days;
            insured += earlier.basis;
        }
        let limit = ceiling * Decimal::from(all_days) / Decimal::from(360) - insured;
        // Negative when pay was taken back: what was insured too much comes off again.
        let basis = (salaries - insured).min(limit);
        InsuredSalary { salary, days, limit: limit.max(Decimal::ZERO), basis }
    }
}
