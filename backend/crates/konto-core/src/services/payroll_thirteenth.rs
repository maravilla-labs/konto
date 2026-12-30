//! The 13th salary: a twelfth of the monthly salaries of the calendar year.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use konto_db::entities::{employee, payroll_setting};
use rust_decimal::Decimal;

use super::payroll_days::{month_index, month_part, month_start, past_reference_age, reference_month};
use super::payroll_details::{PayrollNotice, Thirteenth};
use super::payroll_year::YearSoFar;

/// When it is paid. `off` means that Konto leaves it out.
pub const PAYMENTS: [&str; 4] = ["once", "halves", "monthly", "off"];

const TWELVE: Decimal = Decimal::from_parts(12, 0, 0, false, 0);

/// True when Konto pays this employee a 13th salary.
pub fn is_paid(employee: &employee::Model, settings: &payroll_setting::Model) -> bool {
    employee.annual_salary_13th
        && settings.thirteenth_payment.as_deref().is_some_and(|payment| payment != "off")
}

/// An amount set by hand for one month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fixed {
    pub amount: Decimal,
    /// It is the 13th salary of the year before.
    pub previous_year: bool,
}

/// The employment within one calendar year.
struct Year<'a> {
    settings: &'a payroll_setting::Model,
    so_far: &'a YearSoFar,
    month: i32,
    first: i32,
    last: i32,
    /// Monthly salaries: paid, or expected for months without a payroll run.
    salaries: BTreeMap<i32, Decimal>,
}

impl Year<'_> {
    fn sum(&self, to: i32) -> Decimal {
        self.salaries.range(..=to).map(|(_, salary)| salary).sum()
    }

    fn missing(&self) -> Vec<i32> {
        (self.first..self.month).filter(|m| !self.so_far.lines.contains_key(m)).collect()
    }

    fn pays(&self, payment: &str) -> bool {
        let s = self.settings;
        self.month == self.last
            || match payment {
                "once" => self.month == s.thirteenth_month,
                "halves" => self.month == s.thirteenth_month || self.month == s.thirteenth_first_month,
                "monthly" => true,
                _ => false,
            }
    }

    /// Paid up to last month, by month. A month without a run in Konto was paid
    /// elsewhere, and there as the company has chosen.
    fn paid(&self, payment: &str) -> BTreeMap<i32, Decimal> {
        let mut paid = BTreeMap::new();
        for month in self.first..self.month {
            let before: Decimal = paid.values().sum();
            let amount = match self.so_far.lines.get(&month) {
                Some(line) => line.details.thirteenth_of_the_year(),
                None if payment == "monthly" => self.salaries[&month] / TWELVE,
                None if payment != "off" && month == self.settings.thirteenth_month => {
                    self.sum(self.last) / TWELVE - before
                }
                None if payment == "halves" && month == self.settings.thirteenth_first_month => {
                    self.sum(month) / TWELVE - before
                }
                None => Decimal::ZERO,
            };
            paid.insert(month, amount);
        }
        paid
    }
}

/// The 13th salary of this month, if one is due or set by hand.
pub fn thirteenth(
    employee: &employee::Model,
    settings: &payroll_setting::Model,
    on: NaiveDate,
    monthly_salary: Decimal,
    base_salary: Decimal,
    so_far: &YearSoFar,
    by_hand: Option<Fixed>,
) -> (Option<Thirteenth>, Vec<PayrollNotice>) {
    let fixed = by_hand.map(|f| f.amount);
    let previous_year = by_hand.is_some_and(|f| f.previous_year);
    let mut notices = vec![];
    if !employee.annual_salary_13th {
        return (None, notices);
    }
    let payment = settings.thirteenth_payment.as_deref().unwrap_or_else(|| {
        notices.push(PayrollNotice::new("thirteenth_undecided"));
        "off"
    });
    if payment == "off" && fixed.is_none() {
        return (None, notices);
    }

    let year = employment_in(employee, settings, on, monthly_salary, base_salary, so_far);
    let pays = year.pays(payment);
    if !pays && fixed.is_none() {
        return (None, notices);
    }
    let settles = year.month == year.last;
    let (from, to) = match payment {
        "monthly" if !settles => (year.month, year.month),
        // Paid before the year is over, for the whole year.
        "once" | "halves" if year.month == settings.thirteenth_month => (year.first, year.last),
        _ => (year.first, year.month),
    };
    let paid = year.paid(payment);
    let salaries = year.sum(to) - if from > year.first { year.sum(from - 1) } else { Decimal::ZERO };
    let already_paid = if from > year.first { Decimal::ZERO } else { round2(paid.values().sum()) };
    let due = round2(salaries / TWELVE) - already_paid;
    if due < Decimal::ZERO && fixed.is_none() {
        // Paid ahead for months that somebody then did not work.
        let amount = Some(-due);
        notices.push(PayrollNotice { amount, ..PayrollNotice::new("thirteenth_overpaid") });
    }
    let missing = year.missing();
    if from < year.month && !missing.is_empty() && fixed.is_none() {
        notices.push(PayrollNotice { months: missing, ..PayrollNotice::new("earlier_months_missing") });
    }

    let calculated = if pays { due.max(Decimal::ZERO) } else { Decimal::ZERO };
    let amount = fixed.map_or(calculated, round2);
    let past = |on| past_reference_age(employee.date_of_birth, employee.sex.as_deref(), on);
    let before_reference_age = if previous_year {
        // Earned by the end of the year before.
        let earned_before = NaiveDate::from_ymd_opt(on.year() - 1, 12, 1).is_some_and(|end| !past(end));
        if past(on) && earned_before { amount } else { Decimal::ZERO }
    } else if past(on) {
        let reached = reference_month(employee.date_of_birth, employee.sex.as_deref()) - on.year() * 12 + 1;
        let earned = if from > reached { Decimal::ZERO } else { round2(year.sum(reached.min(to)) / TWELVE) };
        let paid_before: Decimal = year.so_far.lines.values()
            .filter_map(|l| l.details.thirteenth.as_ref()).map(|t| t.before_reference_age).sum::<Decimal>()
            + paid.iter()
                .filter(|(m, _)| **m <= reached && !so_far.lines.contains_key(m))
                .map(|(_, amount)| amount).sum::<Decimal>();
        round2(earned - paid_before).max(Decimal::ZERO).min(amount)
    } else {
        amount
    };
    let result = Thirteenth {
        salaries, from_month: from, to_month: to, already_paid, calculated, amount,
        before_reference_age, fixed: fixed.is_some(), previous_year,
    };
    (Some(result), notices)
}

fn employment_in<'a>(
    employee: &employee::Model,
    settings: &'a payroll_setting::Model,
    on: NaiveDate,
    monthly_salary: Decimal,
    base_salary: Decimal,
    so_far: &'a YearSoFar,
) -> Year<'a> {
    let month = on.month() as i32;
    // Months of this year are 1 to 12; anything outside belongs to another year.
    let of_year = |day: NaiveDate| month_index(day) - on.year() * 12 + 1;
    let first = of_year(employee.employment_start).clamp(1, month);
    let last = employee.employment_end.map_or(12, |end| of_year(end).clamp(month, 12));
    let salary_of = |m: i32| {
        if m == month {
            return base_salary;
        }
        if let Some(line) = so_far.lines.get(&m) {
            return line.details.base_salary;
        }
        month_start(on.year(), m)
            .and_then(|start| {
                month_part(start, employee.employment_start, employee.employment_end, &settings.part_month_method)
            })
            .map_or(Decimal::ZERO, |part| in_proportion(monthly_salary, part.paid, part.of))
    };
    let salaries = (first..=last).map(|m| (m, salary_of(m))).collect();
    Year { settings, so_far, month, first, last, salaries }
}

pub fn in_proportion(amount: Decimal, days: i32, of: i32) -> Decimal {
    if days == of {
        return amount;
    }
    round2(amount * Decimal::from(days) / Decimal::from(of.max(1)))
}

pub fn round2(d: Decimal) -> Decimal {
    d.round_dp(2)
}
