//! Lines of the payslip that say how a figure came about. Ordinary months have none.

use konto_db::entities::payroll_run_line;
use rust_decimal::Decimal;

use super::payroll_details::{InsuredSalary, PayrollLineDetails, Thirteenth};
use super::pdf_payslip::{fmt_money, MONTH_NAMES};

/// Additions to the payslip, as Typst source.
#[derive(Default)]
pub struct PayslipNotes {
    /// Rows above the gross salary.
    pub gross_rows: String,
    /// Behind the names of the contributions.
    pub ahv: String,
    pub alv: String,
    pub nbu: String,
}

impl PayslipNotes {
    pub fn new(line: &payroll_run_line::Model, details: Option<&PayrollLineDetails>) -> Self {
        let Some(d) = details else { return Self::default() };
        let mut notes = Self {
            alv: ceiling(line.gross_salary, d, &d.alv),
            nbu: ceiling(line.gross_salary, d, &d.uvg),
            ..Self::default()
        };
        if let Some(after) = d.after_reference_age.as_ref().filter(|a| !a.allowance.is_zero()) {
            notes.ahv = format!(
                " auf CHF {}, nach Freibetrag von CHF {}",
                fmt_money(d.ahv_basis), fmt_money(after.allowance)
            );
        }
        if !d.is_ordinary() {
            let part = if d.paid_days == d.month_days {
                String::new()
            } else {
                format!(": {} von {} Tagen, voller Monat CHF {}", d.paid_days, d.month_days, fmt_money(d.monthly_salary))
            };
            notes.gross_rows = row(&format!("Monatslohn{part}"), d.base_salary);
            if let Some(t) = d.thirteenth.as_ref().filter(|t| !t.amount.is_zero()) {
                notes.gross_rows += &row(&format!("13. Monatslohn{}", origin(t)), t.amount);
            }
        }
        notes
    }
}

fn row(label: &str, amount: Decimal) -> String {
    format!("  [{label}], [#align(right)[{}]],\n", fmt_money(amount))
}

fn origin(t: &Thirteenth) -> String {
    if t.fixed {
        return String::new();
    }
    let name = |month: i32| {
        usize::try_from(month - 1).ok().and_then(|m| MONTH_NAMES.get(m)).copied().unwrap_or_default()
    };
    let months = if t.from_month == t.to_month {
        name(t.from_month).to_string()
    } else {
        format!("{} bis {}", name(t.from_month), name(t.to_month))
    };
    let paid = if t.already_paid.is_zero() {
        String::new()
    } else {
        format!(", bereits bezahlt CHF {}", fmt_money(t.already_paid))
    };
    format!(": 1/12 von CHF {} ({months}{paid})", fmt_money(t.salaries))
}

fn ceiling(gross: Decimal, details: &PayrollLineDetails, insured: &InsuredSalary) -> String {
    if !details.ceilings_for_year || insured.basis == gross {
        return String::new();
    }
    format!(" auf CHF {}", fmt_money(insured.basis))
}
