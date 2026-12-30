//! Lines of the payslip that say how a figure came about. Ordinary months have none.

use konto_db::entities::payroll_run_line;
use rust_decimal::Decimal;

use super::payroll_details::{InsuredSalary, PayrollLineDetails, Thirteenth};
use super::payslip_labels::{fill, PayslipLabels};

/// Additions to the payslip, as Typst source.
#[derive(Default)]
pub struct PayslipNotes {
    /// Rows above the gross salary.
    pub gross_rows: String,
    /// Behind the names of the contributions.
    pub ahv: String,
    pub alv: String,
    pub nbu: String,
    pub withholding: String,
}

impl PayslipNotes {
    pub(super) fn new(
        line: &payroll_run_line::Model,
        details: Option<&PayrollLineDetails>,
        t: &PayslipLabels,
    ) -> Self {
        let Some(d) = details else { return Self::default() };
        let mut notes = Self {
            alv: ceiling(line.gross_salary, d, &d.alv, t),
            nbu: ceiling(line.gross_salary, d, &d.uvg, t),
            ..Self::default()
        };
        if d.withholding_basis > line.gross_salary {
            notes.withholding = with_amount(t.on_amount, d.withholding_basis);
        }
        if let Some(after) = d.after_reference_age.as_ref().filter(|a| !a.allowance.is_zero()) {
            notes.ahv = with_amount(t.on_amount, d.ahv_basis) + &with_amount(t.after_allowance, after.allowance);
        }
        if !d.is_ordinary() {
            let part = if d.paid_days == d.month_days {
                String::new()
            } else {
                fill(t.part_month, &[
                    ("paid", &d.paid_days.to_string()),
                    ("all", &d.month_days.to_string()),
                    ("salary", &fmt_money(d.monthly_salary)),
                ])
            };
            notes.gross_rows = row(&format!("{}{part}", t.monthly_salary), d.base_salary);
            if let Some(extra) = d.thirteenth.as_ref().filter(|extra| !extra.amount.is_zero()) {
                notes.gross_rows += &row(&format!("{}{}", t.thirteenth, origin(extra, t)), extra.amount);
            }
        }
        notes
    }
}

fn row(label: &str, amount: Decimal) -> String {
    format!("  [{label}], [#align(right)[{}]],\n", fmt_money(amount))
}

fn with_amount(text: &str, amount: Decimal) -> String {
    fill(text, &[("amount", &fmt_money(amount))])
}

fn origin(extra: &Thirteenth, t: &PayslipLabels) -> String {
    if extra.fixed {
        return String::new();
    }
    let (from, to) = (t.month(extra.from_month), t.month(extra.to_month));
    let months =
        if from == to { from.to_string() } else { fill(t.month_range, &[("from", from), ("to", to)]) };
    let paid = if extra.already_paid.is_zero() {
        String::new()
    } else {
        with_amount(t.already_paid, extra.already_paid)
    };
    fill(t.thirteenth_origin, &[("salaries", &fmt_money(extra.salaries)), ("months", &months), ("paid", &paid)])
}

fn ceiling(gross: Decimal, details: &PayrollLineDetails, insured: &InsuredSalary, t: &PayslipLabels) -> String {
    if !details.ceilings_for_year || insured.basis == gross {
        return String::new();
    }
    with_amount(t.on_amount, insured.basis)
}

pub(super) fn esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('#', "\\#")
        .replace('*', "\\*")
        .replace('_', "\\_")
        .replace('@', "\\@")
        .replace('<', "\\<")
        .replace('>', "\\>")
        .replace('$', "\\$")
}

pub(super) fn fmt_rate(d: Decimal) -> String {
    let s = format!("{}", d.normalize());
    s
}

/// A contribution can be paid back when the allowance is worked out for the year.
/// Without the backslash, Typst makes a list of a leading sign.
pub(super) fn deduction(amount: Decimal) -> String {
    let sign = if amount < Decimal::ZERO { "\\+" } else { "\\-" };
    format!("{sign} {}", fmt_money(amount.abs()))
}

pub(super) fn fmt_money(d: Decimal) -> String {
    let s = format!("{:.2}", d);
    let parts: Vec<&str> = s.split('.').collect();
    let int_part = parts[0];
    let dec_part = parts.get(1).unwrap_or(&"00");
    let neg = int_part.starts_with('-');
    let digits: String = int_part.chars().filter(|c| c.is_ascii_digit()).collect();
    let formatted: String = digits
        .chars()
        .rev()
        .collect::<Vec<_>>()
        .chunks(3)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("'")
        .chars()
        .rev()
        .collect();
    if neg {
        format!("-{formatted}.{dec_part}")
    } else {
        format!("{formatted}.{dec_part}")
    }
}
