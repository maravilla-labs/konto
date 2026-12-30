//! Unpaid leave in the payroll of a month (TD-111).

use chrono::{Days, NaiveDate};
use konto_db::entities::{employee, employee_leave, payroll_setting};

use super::payroll_days::{days_between, insurance_days, month_end, month_index, month_part, MonthPart};

/// What unpaid leave changes in one month.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeaveMonth {
    /// There is unpaid leave on a day of employment in this month.
    pub any: bool,
    /// Days of 30 without pension fund contributions.
    pub without_bvg: i32,
    /// The family allowances have stopped (Art. 10 para. 1bis FamZV).
    pub allowances_stop: bool,
}

/// The part of the month that is paid, with the leave taken off. The days of
/// insurance stay: the employment goes on (Art. 2 AVIV).
pub fn month_with_leave(
    first: NaiveDate,
    employee: &employee::Model,
    settings: &payroll_setting::Model,
    leaves: &[employee_leave::Model],
) -> Option<(MonthPart, LeaveMonth)> {
    let method = settings.part_month_method.as_str();
    let mut part = month_part(first, employee.employment_start, employee.employment_end, method)?;
    let last = month_end(first);
    let from = employee.employment_start.max(first);
    let to = employee.employment_end.unwrap_or(last).min(last);
    let counted = method == "calendar_days" || method == "working_days";
    let mut month = LeaveMonth::default();
    let (mut unpaid, mut unpaid_insured) = (0, 0);
    let mut chain_start = None;
    for (start, end, bvg_continues) in periods(leaves) {
        let (a, b) = (start.max(from), end.min(to));
        if a > b {
            continue;
        }
        month.any = true;
        chain_start.get_or_insert_with(|| chain_of(leaves, start));
        let insured = insurance_days(first, a, b);
        unpaid_insured += insured;
        unpaid += if counted { days_between(a, b, method) } else { insured };
        if !bvg_continues {
            month.without_bvg += insured;
        }
    }
    if !month.any {
        return Some((part, month));
    }
    month.without_bvg = month.without_bvg.min(part.insured);
    if counted && part == MonthPart::FULL {
        let all = days_between(first, last, method);
        part = MonthPart { paid: all, of: all, insured: 30 };
    }
    let whole = unpaid_insured >= part.insured;
    part.paid = if whole { 0 } else { (part.paid - unpaid).max(0) };
    // Paid for the month the leave starts in and the three after it, and again
    // from the month in which work resumes.
    month.allowances_stop =
        whole && chain_start.is_some_and(|start| month_index(first) > month_index(start) + 3);
    Some((part, month))
}

fn periods(leaves: &[employee_leave::Model]) -> Vec<(NaiveDate, NaiveDate, bool)> {
    leaves.iter().map(|l| (l.start_date, l.end_date, l.bvg_continues)).collect()
}

/// The first day of the leave that goes on at `start` without a day of work.
fn chain_of(leaves: &[employee_leave::Model], mut start: NaiveDate) -> NaiveDate {
    while let Some(before) = leaves.iter().find(|l| l.end_date.checked_add_days(Days::new(1)) == Some(start)) {
        start = before.start_date;
    }
    start
}
