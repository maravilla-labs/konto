//! What a correction of an approved month means for reporting and time limits.

use chrono::{Datelike, Utc};
use konto_db::entities::employee;
use rust_decimal::Decimal;

use super::payroll_amounts::Amounts;
use super::payroll_details::PayrollNotice;

/// Codes of the notices: `correction_refund` (AHVG Art. 16 para. 3),
/// `correction_report` (AHVV Art. 36), `correction_earlier_year` (AHVG Art.
/// 30ter and WBB no. 2036-2039), `correction_withholding` (Kreisschreiben 45 of the ESTV, 9.4),
/// `correction_later_months`.
pub fn notices(year: i32, difference: &Amounts, employee: &employee::Model, later: &[i32]) -> Vec<PayrollNotice> {
    let mut notices = vec![];
    if difference.is_zero() {
        return notices;
    }
    let contributions = difference.ahv_employee + difference.ahv_employer
        + difference.alv_employee + difference.alv_employer;
    if contributions < Decimal::ZERO {
        notices.push(PayrollNotice::new("correction_refund"));
    }
    if !contributions.is_zero() {
        notices.push(PayrollNotice::new("correction_report"));
    }
    // The correction is paid this year at the earliest.
    if year < Utc::now().date_naive().year() {
        notices.push(PayrollNotice::new("correction_earlier_year"));
    }
    if employee.is_quellensteuer && !difference.quellensteuer.is_zero() {
        notices.push(PayrollNotice::new("correction_withholding"));
    }
    if !later.is_empty() {
        notices.push(PayrollNotice { months: later.to_vec(), ..PayrollNotice::new("correction_later_months") });
    }
    notices
}
