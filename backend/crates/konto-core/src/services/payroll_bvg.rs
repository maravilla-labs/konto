//! Contributions to the pension fund (BVG).

use chrono::{Datelike, NaiveDate};
use konto_db::entities::payroll_setting;
use rust_decimal::Decimal;

use super::payroll_days::past_reference_age;
use super::payroll_thirteenth::round2;

/// How the pension fund bills part months.
pub const PART_MONTHS: [&str; 2] = ["days", "larger_part"];

const HUNDRED: Decimal = Decimal::from_parts(100, 0, 0, false, 0);
const TWELVE: Decimal = Decimal::from_parts(12, 0, 0, false, 0);

/// Insured salary per year in the pension fund, zero when not insured.
pub fn bvg_salary(gross_annual: Decimal, settings: &payroll_setting::Model) -> Decimal {
    // Only a salary above the threshold is insured (Art. 2 and 7 BVG)
    if gross_annual <= settings.bvg_entry_threshold {
        return Decimal::ZERO;
    }
    (gross_annual - settings.bvg_coordination_deduction)
        .max(settings.bvg_min_insured_salary)
        .min(settings.bvg_max_insured_salary)
}

/// Pension fund contributions of a month: (employee, employer).
pub fn calculate_bvg(
    salary: Decimal,
    rate_pct: Decimal,
    insured_days: i32,
    settings: &payroll_setting::Model,
) -> (Decimal, Decimal) {
    // The law leaves part months to the rules of the pension fund.
    let days = match settings.bvg_part_month.as_str() {
        "larger_part" if insured_days > 15 => 30,
        "larger_part" => 0,
        _ => insured_days,
    };
    let month = salary * rate_pct / HUNDRED / TWELVE;
    let month = if days == 30 { month } else { month * Decimal::from(days) / Decimal::from(30) };
    let monthly_total = round2(month);

    let employer_share = settings.bvg_employer_share_pct / HUNDRED;
    let employer_amount = round2(monthly_total * employer_share);
    (monthly_total - employer_amount, employer_amount)
}

/// Age as the social insurances count it: calendar year minus year of birth,
/// whatever the birthday (BVG savings: Art. 13 BVV 2).
pub fn calendar_age(dob: NaiveDate, on_date: NaiveDate) -> i32 {
    on_date.year() - dob.year()
}

/// BVG savings plus risk rate in percent, zero when not compulsorily insured:
/// risk starts with the year of the 18th birthday, savings with the 25th.
pub fn bvg_total_rate(
    dob: NaiveDate,
    sex: Option<&str>,
    run_date: NaiveDate,
    settings: &payroll_setting::Model,
) -> Decimal {
    let age = calendar_age(dob, run_date);
    if age < 18 || past_reference_age(dob, sex, run_date) {
        return Decimal::ZERO;
    }
    let savings = match age {
        ..=24 => Decimal::ZERO,
        25..=34 => settings.bvg_rate_25_34,
        35..=44 => settings.bvg_rate_35_44,
        45..=54 => settings.bvg_rate_45_54,
        _ => settings.bvg_rate_55_65,
    };
    savings + settings.bvg_risk_rate
}
