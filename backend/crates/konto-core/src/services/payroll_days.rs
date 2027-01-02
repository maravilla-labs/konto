//! Days of a month for payroll, and the reference age (TD-105).

use chrono::{Datelike, Months, NaiveDate, Weekday};

/// How the salary of part of a month is worked out.
pub const PART_MONTH_METHODS: [&str; 3] = ["days_30", "calendar_days", "working_days"];

/// The part of one month in which somebody is employed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthPart {
    /// Days that are paid, out of `of`.
    pub paid: i32,
    pub of: i32,
    /// Days of insurance, out of 30 in every month.
    pub insured: i32,
}

impl MonthPart {
    pub const FULL: Self = Self { paid: 30, of: 30, insured: 30 };

    pub fn is_full(self) -> bool {
        self.insured == 30 && self.paid == self.of
    }
}

pub fn month_start(year: i32, month: i32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, u32::try_from(month).ok()?, 1)
}

pub(super) fn month_end(first: NaiveDate) -> NaiveDate {
    first.checked_add_months(Months::new(1)).and_then(|d| d.pred_opt()).unwrap_or(first)
}

/// The part of the month that starts on `first`. Nothing when not employed then.
pub fn month_part(
    first: NaiveDate,
    start: NaiveDate,
    end: Option<NaiveDate>,
    method: &str,
) -> Option<MonthPart> {
    let last = month_end(first);
    let from = start.max(first);
    let to = end.unwrap_or(last).min(last);
    if from > to {
        return None;
    }
    if from == first && to == last {
        return Some(MonthPart::FULL);
    }
    let insured = insurance_days(first, from, to);
    let (paid, of) = match method {
        "calendar_days" | "working_days" => {
            (days_between(from, to, method), days_between(first, last, method))
        }
        _ => (insured, 30),
    };
    Some(MonthPart { paid, of, insured })
}

/// Days of insurance from `from` to `to`, both in the month that starts on `first`.
pub(super) fn insurance_days(first: NaiveDate, from: NaiveDate, to: NaiveDate) -> i32 {
    insurance_day(to) - (if from == first { 1 } else { insurance_day(from) }) + 1
}

/// Calendar or working days from `from` to `to`.
pub(super) fn days_between(from: NaiveDate, to: NaiveDate, method: &str) -> i32 {
    let days = from.iter_days().take_while(|d| *d <= to);
    let count = days.filter(|d| method != "working_days" || is_working_day(*d)).count();
    i32::try_from(count).unwrap_or(0)
}

/// Monday to Friday. Public holidays differ by canton and count as working days.
fn is_working_day(day: NaiveDate) -> bool {
    !matches!(day.weekday(), Weekday::Sat | Weekday::Sun)
}

/// Every month has 30 days of insurance: the 31st counts as the 30th, and the
/// 28th and 29th of February too (Kreisschreiben 45 of the ESTV, 6.6).
fn insurance_day(day: NaiveDate) -> i32 {
    let last = if day.month() == 2 { 28 } else { 30 };
    if day.day() >= last { 30 } else { day.day() as i32 }
}

/// Months since year 0, to compare months.
pub fn month_index(day: NaiveDate) -> i32 {
    day.year() * 12 + day.month0() as i32
}

/// The month in which somebody reaches the reference age (Art. 21 AHVG): 65, and
/// less for women born before 1964 (AHV/IV leaflet 2.01, no. 2).
pub fn reference_month(born: NaiveDate, sex: Option<&str>) -> i32 {
    let earlier = match (sex, born.year()) {
        (Some("female"), ..=1960) => 12,
        (Some("female"), 1961) => 9,
        (Some("female"), 1962) => 6,
        (Some("female"), 1963) => 3,
        _ => 0,
    };
    month_index(born) + 65 * 12 - earlier
}

/// True from the month after the 70th birthday: nobody stays in the pension
/// fund longer (Art. 33b BVG).
pub fn past_bvg_age(born: NaiveDate, on: NaiveDate) -> bool {
    month_index(on) > month_index(born) + 70 * 12
}

/// True from the month after reaching the reference age.
pub fn past_reference_age(born: NaiveDate, sex: Option<&str>, on: NaiveDate) -> bool {
    month_index(on) > reference_month(born, sex)
}
