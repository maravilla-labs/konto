use chrono::{Datelike, NaiveDate};
use konto_db::entities::{employee, payroll_setting};
use rust_decimal::Decimal;

use super::payroll_bvg::{bvg_salary, bvg_total_rate, calculate_bvg, calendar_age};
use super::payroll_days::{month_start, past_bvg_age, past_reference_age, MonthPart};
use super::payroll_details::{AfterReferenceAge, InsuredSalary, PayrollLineDetails, PayrollNotice};
use super::payroll_leave::LeaveMonth;
use super::payroll_thirteenth::{in_proportion, is_paid, round2, thirteenth, Fixed};
use super::payroll_year::YearSoFar;

const HUNDRED: Decimal = Decimal::from_parts(100, 0, 0, false, 0);
const TWELVE: Decimal = Decimal::from_parts(12, 0, 0, false, 0);

/// Result of calculating a single employee's payroll line.
#[derive(Debug, Clone)]
pub struct PayrollLineCalc {
    pub gross_salary: Decimal,
    pub ahv_employee: Decimal,
    pub ahv_employer: Decimal,
    pub alv_employee: Decimal,
    pub alv_employer: Decimal,
    pub bvg_employee: Decimal,
    pub bvg_employer: Decimal,
    pub nbu_employee: Decimal,
    pub bu_employer: Decimal,
    pub ktg_employee: Decimal,
    pub ktg_employer: Decimal,
    pub fak_employer: Decimal,
    pub quellensteuer: Decimal,
    pub child_allowance: Decimal,
    pub net_salary: Decimal,
    pub payout_amount: Decimal,
    pub total_employer_cost: Decimal,
    pub details: PayrollLineDetails,
}

/// A contribution in percent of the salary it is paid on.
fn contribution(basis: Decimal, rate_pct: Decimal) -> Decimal {
    round2(basis * rate_pct / HUNDRED)
}

/// Salary after the reference age with contributions to AHV/IV/EO. The allowance
/// counts for the year: 1/12 for each month begun (Art. 6quater AHVV).
fn after_reference_age(
    employee: &employee::Model,
    settings: &payroll_setting::Model,
    salary: Decimal,
    so_far: &YearSoFar,
    notices: &mut Vec<PayrollNotice>,
) -> AfterReferenceAge {
    let earlier: Vec<&AfterReferenceAge> =
        so_far.lines.values().filter_map(|l| l.details.after_reference_age.as_ref()).collect();
    // The choice made with the first salary holds for the calendar year.
    let waived = earlier.first().map_or(employee.ahv_allowance_waived, |first| first.waived);
    if waived != employee.ahv_allowance_waived {
        notices.push(PayrollNotice::new("waiver_next_year"));
    }
    if waived {
        return AfterReferenceAge { waived, salary, allowance: Decimal::ZERO };
    }
    let months = Decimal::from(earlier.len() + 1);
    let salaries = earlier.iter().map(|e| e.salary).sum::<Decimal>() + salary;
    let used: Decimal = earlier.iter().map(|e| e.allowance).sum();
    let so_far_free = round2(settings.ahv_allowance_year * months / TWELVE).min(salaries);
    AfterReferenceAge { waived, salary, allowance: so_far_free - used }
}

/// Calculate the full payroll line for one employee. `fixed_thirteenth` replaces
/// the 13th salary of this month.
pub fn calculate_payroll_line(
    employee: &employee::Model,
    settings: &payroll_setting::Model,
    run_date: NaiveDate,
    so_far: &YearSoFar,
    fixed_thirteenth: Option<Fixed>,
) -> PayrollLineCalc {
    let monthly_salary = round2(employee.gross_monthly_salary * (employee.employment_percentage / HUNDRED));
    let (part, leave) = month_start(run_date.year(), run_date.month() as i32)
        .and_then(|first| so_far.part(employee, settings, first))
        .unwrap_or((MonthPart::FULL, LeaveMonth::default()));
    let base_salary = in_proportion(monthly_salary, part.paid, part.of);
    let (extra, mut notices) = thirteenth(
        employee, settings, run_date, monthly_salary, base_salary, so_far, fixed_thirteenth,
    );
    let extra_amount = extra.as_ref().map(|t| t.amount).unwrap_or_default();
    let extra_before = extra.as_ref().map(|t| t.before_reference_age).unwrap_or_default();
    let gross_salary = base_salary + extra_amount;
    let insured_salary = gross_salary + so_far.back_pay;

    let sex = employee.sex.as_deref();
    let past_age = past_reference_age(employee.date_of_birth, sex, run_date);
    // No AHV, and so no ALV or FAK, before the year of the 18th birthday
    let minor = calendar_age(employee.date_of_birth, run_date) < 18;

    // AHV/IV/EO. What was earned before the reference age has no allowance, also
    // when it is paid later (AHV/IV leaflet 2.01, no. 15 and 21).
    let after_age = past_age.then(|| {
        after_reference_age(employee, settings, insured_salary - extra_before, so_far, &mut notices)
    });
    let ahv_basis = match &after_age {
        _ if minor => Decimal::ZERO,
        Some(after) => insured_salary - after.allowance,
        None => insured_salary,
    };
    let ahv_employee = contribution(ahv_basis, settings.ahv_iv_eo_rate_employee);
    let ahv_employer = contribution(ahv_basis, settings.ahv_iv_eo_rate_employer);

    // Ceilings are yearly. A month takes a twelfth only as long as that gives
    // the same as counting the year so far.
    let special_month = !part.is_full()
        || !extra_amount.is_zero()
        || !so_far.back_pay.is_zero()
        || so_far.has_special_month();
    let mut for_year = special_month;

    let whole_year = so_far.with_usual_months(employee, settings, run_date, monthly_salary);

    // ALV ends with the month of reaching the reference age
    let (alv_salary, alv_days) = match (minor, past_age) {
        (true, _) => (Decimal::ZERO, 0),
        (_, true) => (extra_before, 0),
        _ => (insured_salary, part.insured),
    };
    let mut insure = |salary, days, ceiling, of: fn(&PayrollLineDetails) -> &InsuredSalary| {
        let month = whole_year.insure(salary, days, ceiling, false, of);
        let year = whole_year.insure(salary, days, ceiling, true, of);
        let differs = year.basis != month.basis;
        for_year |= differs;
        if special_month || differs { year } else { month }
    };
    let alv = insure(alv_salary, alv_days, settings.alv_salary_cap, |d| &d.alv);
    let alv_employee = contribution(alv.basis, settings.alv_rate_employee);
    let alv_employer = contribution(alv.basis, settings.alv_rate_employer);

    // BVG: the salary of a whole year, also for somebody who joins or leaves
    // (Art. 2 para. 2 BVG). It ends with the month of the reference age.
    let gross_annual = monthly_salary * TWELVE
        + if is_paid(employee, settings) { monthly_salary } else { Decimal::ZERO };
    // Unless the person stays insured (Art. 33b BVG).
    let continued = employee
        .bvg_after_reference_rate
        .filter(|_| past_age && !past_bvg_age(employee.date_of_birth, run_date));
    let bvg_rate = continued.unwrap_or_else(|| bvg_total_rate(employee.date_of_birth, sex, run_date, settings));
    let bvg_salary = if employee.bvg_insured && !bvg_rate.is_zero() {
        bvg_salary(gross_annual, settings)
    } else {
        Decimal::ZERO
    };
    let (bvg_employee, bvg_employer) = calculate_bvg(bvg_salary, bvg_rate, part.insured - leave.without_bvg, settings);

    // Accident insurance: NBU paid by the employee, BU by the employer. It has no
    // allowance after the reference age (Art. 22 para. 2 UVV).
    let (uvg_salary, uvg_days) =
        if employee.uvg_insured { (insured_salary, part.insured) } else { (Decimal::ZERO, 0) };
    let uvg = insure(uvg_salary, uvg_days, settings.uvg_max_salary, |d| &d.uvg);
    let nbu_employee = contribution(uvg.basis, settings.nbu_rate_employee);
    let bu_employer = contribution(uvg.basis, settings.bu_rate_employer);

    // KTG
    let ktg_salary = if employee.ktg_insured { gross_salary } else { Decimal::ZERO };
    let ktg_employee = contribution(ktg_salary, settings.ktg_rate_employee);
    let ktg_employer = contribution(ktg_salary, settings.ktg_rate_employer);

    // FAK (employer pays) on the salary with AHV (Art. 16 para. 2 FamZG)
    let fak_employer = contribution(ahv_basis, settings.fak_rate_employer);

    // Child allowance, for the days employed (FamZWL no. 511)
    let child_allowance = if employee.has_children && !leave.allowances_stop {
        let month = round2(employee.child_allowance_amount * Decimal::from(employee.number_of_children));
        in_proportion(month, part.insured, 30)
    } else {
        Decimal::ZERO
    };

    // Withholding tax on all gross income, child allowances included
    // (Kreisschreiben 45 of the ESTV, 3.2.1)
    let withholding_basis =
        if employee.is_quellensteuer { gross_salary + child_allowance } else { Decimal::ZERO };
    let quellensteuer =
        contribution(withholding_basis, employee.quellensteuer_rate.unwrap_or(Decimal::ZERO));
    if employee.is_quellensteuer && !extra_amount.is_zero() {
        // The 13th salary counts for the rate in the month it is paid.
        notices.push(PayrollNotice::new("withholding_rate"));
    }
    let told = so_far.lines.values().any(|l| l.details.withholding_basis > l.line_salary());
    if employee.is_quellensteuer && !child_allowance.is_zero() && !told {
        notices.push(PayrollNotice::new("withholding_allowance"));
    }

    notices.extend(age_notices(employee, run_date, after_age.as_ref(), so_far));
    if for_year && (alv.basis < alv.salary || uvg.basis < uvg.salary) {
        let told = notices.iter().any(|n| n.code == "earlier_months_missing");
        let months = so_far.missing_months(employee, run_date);
        if !told && !months.is_empty() {
            notices.push(PayrollNotice { months, ..PayrollNotice::new("earlier_months_missing") });
        }
    }

    if leave.any {
        if !minor {
            notices.push(PayrollNotice::new("leave_ahv_minimum"));
        }
        if employee.uvg_insured {
            notices.push(PayrollNotice::new("leave_accident"));
        }
        if employee.has_children && leave.allowances_stop {
            notices.push(PayrollNotice::new("leave_allowance_stops"));
        }
    }

    let employee_deductions = ahv_employee + alv_employee + bvg_employee + nbu_employee + ktg_employee;
    let net_salary = gross_salary - employee_deductions - quellensteuer;
    let payout_amount = net_salary + child_allowance;
    if payout_amount < Decimal::ZERO {
        let amount = Some(-payout_amount);
        notices.push(PayrollNotice { amount, ..PayrollNotice::new("employee_owes") });
    }
    let employer_contributions =
        ahv_employer + alv_employer + bvg_employer + bu_employer + ktg_employer + fak_employer;

    PayrollLineCalc {
        gross_salary,
        ahv_employee, ahv_employer,
        alv_employee, alv_employer,
        bvg_employee, bvg_employer,
        nbu_employee, bu_employer,
        ktg_employee, ktg_employer,
        fak_employer,
        quellensteuer,
        child_allowance,
        net_salary,
        payout_amount,
        total_employer_cost: gross_salary + employer_contributions,
        details: PayrollLineDetails {
            corrections: vec![],
            correction_only: false,
            set_off: Decimal::ZERO,
            monthly_salary,
            base_salary,
            paid_days: part.paid,
            month_days: part.of,
            insured_days: part.insured,
            thirteenth: extra,
            after_reference_age: after_age,
            ahv_basis,
            alv,
            uvg,
            ceilings_for_year: for_year,
            bvg_salary,
            bvg_rate,
            withholding_basis,
            notices,
        },
    }
}

fn age_notices(
    employee: &employee::Model,
    on: NaiveDate,
    after_age: Option<&AfterReferenceAge>,
    so_far: &YearSoFar,
) -> Vec<PayrollNotice> {
    let born = employee.date_of_birth;
    let mut notices = vec![];
    if employee.sex.is_none() && past_reference_age(born, Some("female"), on) && after_age.is_none() {
        notices.push(PayrollNotice::new("sex_missing"));
    }
    // Earlier payslips are not changed, so their contributions stay as they are.
    let months: Vec<i32> = so_far.lines.iter()
        .filter(|(month, line)| {
            line.without_details
                && month_start(on.year(), **month)
                    .is_some_and(|m| past_reference_age(born, employee.sex.as_deref(), m))
        })
        .map(|(month, _)| *month)
        .collect();
    if after_age.is_some_and(|a| !a.waived) && !months.is_empty() {
        notices.push(PayrollNotice { months, ..PayrollNotice::new("allowance_from_now") });
    }
    notices
}
