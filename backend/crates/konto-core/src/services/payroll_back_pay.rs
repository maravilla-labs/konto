//! Contributions on corrections of earlier years (TD-112). While the employment
//! goes on, they follow the rates and ceilings of the year they are paid; after
//! it has ended, those of the year earned (BSV, WBB no. 2036-2039).

use chrono::{Datelike, NaiveDate};
use konto_db::entities::{employee, payroll_setting};
use rust_decimal::Decimal;

use super::payroll_calculation::{calculate_payroll_line, PayrollLineCalc};
use super::payroll_details::SettledCorrection;
use super::payroll_thirteenth::Fixed;
use super::payroll_year::YearSoFar;

/// The month's line. The contributions of the corrections of earlier years are
/// put in their place, worked out together with this salary.
pub fn calculate(
    employee: &employee::Model,
    settings: &payroll_setting::Model,
    run_date: NaiveDate,
    so_far: &YearSoFar,
    fixed: Option<Fixed>,
    corrections: &mut [SettledCorrection],
) -> PayrollLineCalc {
    let calc = calculate_payroll_line(employee, settings, run_date, so_far, fixed);
    let earlier: Vec<usize> = (0..corrections.len())
        .filter(|i| corrections[*i].year < run_date.year())
        .collect();
    let back_pay: Decimal = earlier.iter().map(|i| corrections[*i].difference.gross_salary).sum();
    let Some(last) = earlier.last().copied() else { return calc };
    if back_pay.is_zero() {
        return calc;
    }
    let with_back = YearSoFar { back_pay, ..so_far.clone() };
    let with = calculate_payroll_line(employee, settings, run_date, &with_back, fixed);

    for i in earlier {
        let d = &mut corrections[i].difference;
        let here = i == last;
        let of = |total: Decimal| if here { total } else { Decimal::ZERO };
        d.ahv_employee = of(with.ahv_employee - calc.ahv_employee);
        d.ahv_employer = of(with.ahv_employer - calc.ahv_employer);
        d.alv_employee = of(with.alv_employee - calc.alv_employee);
        d.alv_employer = of(with.alv_employer - calc.alv_employer);
        d.nbu_employee = of(with.nbu_employee - calc.nbu_employee);
        d.bu_employer = of(with.bu_employer - calc.bu_employer);
        d.fak_employer = of(with.fak_employer - calc.fak_employer);
        let employee_share =
            d.ahv_employee + d.alv_employee + d.bvg_employee + d.nbu_employee + d.ktg_employee;
        d.net_salary = d.gross_salary - employee_share - d.quellensteuer;
        d.payout_amount = d.net_salary + d.child_allowance;
        d.total_employer_cost = d.gross_salary + d.ahv_employer + d.alv_employer + d.bvg_employer
            + d.bu_employer + d.ktg_employer + d.fak_employer;
    }
    // Later months must see what was insured with the back pay.
    let mut calc = calc;
    calc.details.ahv_basis = with.details.ahv_basis;
    calc.details.alv = with.details.alv;
    calc.details.uvg = with.details.uvg;
    calc.details.after_reference_age = with.details.after_reference_age;
    calc.details.ceilings_for_year = with.details.ceilings_for_year;
    calc
}
