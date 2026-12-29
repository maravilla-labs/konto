use chrono::{Datelike, NaiveDate};
use konto_db::entities::{employee, payroll_setting};
use rust_decimal::Decimal;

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
}

/// Calculate AHV/IV/EO contribution: gross * rate / 100
pub fn calculate_ahv(gross_monthly: Decimal, rate_pct: Decimal) -> Decimal {
    round2(gross_monthly * rate_pct / HUNDRED)
}

/// Calculate ALV contribution (monthly, capped at annual salary cap).
/// If annual gross exceeds cap, ALV is based on cap/12.
pub fn calculate_alv(
    gross_monthly: Decimal,
    gross_annual: Decimal,
    rate_pct: Decimal,
    salary_cap: Decimal,
) -> Decimal {
    let basis = if gross_annual > salary_cap {
        salary_cap / TWELVE
    } else {
        gross_monthly
    };
    round2(basis * rate_pct / HUNDRED)
}

/// Calculate BVG (occupational pension) based on employee age and coordinated salary.
/// Returns (employee_share, employer_share).
pub fn calculate_bvg(
    gross_annual: Decimal,
    employee_dob: NaiveDate,
    run_date: NaiveDate,
    settings: &payroll_setting::Model,
) -> (Decimal, Decimal) {
    // Only a salary above the threshold is insured (Art. 2 and 7 BVG)
    if gross_annual <= settings.bvg_entry_threshold {
        return (Decimal::ZERO, Decimal::ZERO);
    }

    // Coordinated (insured) salary = annual gross - coordination deduction
    let coordinated = gross_annual - settings.bvg_coordination_deduction;
    let coordinated = coordinated.max(settings.bvg_min_insured_salary);
    let coordinated = coordinated.min(settings.bvg_max_insured_salary);

    let total_rate = bvg_total_rate(employee_dob, run_date, settings);

    // Monthly total contribution
    let monthly_total = round2(coordinated * total_rate / HUNDRED / TWELVE);

    // Split between employee and employer
    let employer_share = settings.bvg_employer_share_pct / HUNDRED;
    let employer_amount = round2(monthly_total * employer_share);
    let employee_amount = monthly_total - employer_amount;

    (employee_amount, employer_amount)
}

/// Calculate NBU (non-occupational accident insurance): monthly, capped.
pub fn calculate_nbu(
    gross_monthly: Decimal,
    gross_annual: Decimal,
    rate_pct: Decimal,
    uvg_max_salary: Decimal,
) -> Decimal {
    let basis = if gross_annual > uvg_max_salary {
        uvg_max_salary / TWELVE
    } else {
        gross_monthly
    };
    round2(basis * rate_pct / HUNDRED)
}

/// Calculate the full payroll line for one employee.
pub fn calculate_payroll_line(
    employee: &employee::Model,
    settings: &payroll_setting::Model,
    run_date: NaiveDate,
) -> PayrollLineCalc {
    let pct = employee.employment_percentage / HUNDRED;
    let gross_monthly = round2(employee.gross_monthly_salary * pct);
    let gross_annual = gross_monthly * TWELVE;

    // No AHV, and so no ALV or FAK, before the year of the 18th birthday
    let ahv_salary = if calendar_age(employee.date_of_birth, run_date) < 18 {
        Decimal::ZERO
    } else {
        gross_monthly
    };

    // AHV/IV/EO
    let ahv_employee = calculate_ahv(ahv_salary, settings.ahv_iv_eo_rate_employee);
    let ahv_employer = calculate_ahv(ahv_salary, settings.ahv_iv_eo_rate_employer);

    // ALV ends with the month of reaching the reference age
    let alv_salary = if past_reference_age(employee.date_of_birth, run_date) {
        Decimal::ZERO
    } else {
        ahv_salary
    };
    let alv_employee = calculate_alv(
        alv_salary, alv_salary * TWELVE, settings.alv_rate_employee, settings.alv_salary_cap,
    );
    let alv_employer = calculate_alv(
        alv_salary, alv_salary * TWELVE, settings.alv_rate_employer, settings.alv_salary_cap,
    );

    // BVG
    let (bvg_employee, bvg_employer) = if employee.bvg_insured {
        calculate_bvg(gross_annual, employee.date_of_birth, run_date, settings)
    } else {
        (Decimal::ZERO, Decimal::ZERO)
    };

    let uvg_salary = if employee.uvg_insured { gross_monthly } else { Decimal::ZERO };
    let ktg_salary = if employee.ktg_insured { gross_monthly } else { Decimal::ZERO };

    // NBU (employee pays)
    let nbu_employee = calculate_nbu(
        uvg_salary, uvg_salary * TWELVE, settings.nbu_rate_employee, settings.uvg_max_salary,
    );

    // BU (employer pays)
    let bu_employer = calculate_nbu(
        uvg_salary, uvg_salary * TWELVE, settings.bu_rate_employer, settings.uvg_max_salary,
    );

    // KTG
    let ktg_employee = round2(ktg_salary * settings.ktg_rate_employee / HUNDRED);
    let ktg_employer = round2(ktg_salary * settings.ktg_rate_employer / HUNDRED);

    // FAK (employer pays)
    let fak_employer = round2(ahv_salary * settings.fak_rate_employer / HUNDRED);

    // Quellensteuer (withholding tax)
    let quellensteuer = if employee.is_quellensteuer {
        let rate = employee.quellensteuer_rate.unwrap_or(Decimal::ZERO);
        round2(gross_monthly * rate / HUNDRED)
    } else {
        Decimal::ZERO
    };

    // Child allowance
    let child_allowance = if employee.has_children {
        round2(employee.child_allowance_amount * Decimal::from(employee.number_of_children))
    } else {
        Decimal::ZERO
    };

    // Net salary = gross - employee deductions - quellensteuer
    let employee_deductions = ahv_employee + alv_employee + bvg_employee + nbu_employee + ktg_employee;
    let net_salary = gross_monthly - employee_deductions - quellensteuer;

    // Payout = net + child allowance
    let payout_amount = net_salary + child_allowance;

    // Total employer cost = gross + employer contributions
    let employer_contributions = ahv_employer + alv_employer + bvg_employer + bu_employer + ktg_employer + fak_employer;
    let total_employer_cost = gross_monthly + employer_contributions;

    PayrollLineCalc {
        gross_salary: gross_monthly,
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
        total_employer_cost,
    }
}

/// Age as the social insurances count it: calendar year minus year of birth,
/// whatever the birthday (BVG savings: Art. 13 BVV 2).
fn calendar_age(dob: NaiveDate, on_date: NaiveDate) -> i32 {
    on_date.year() - dob.year()
}

/// True from the month after the 65th birthday. The transitional reference age
/// of women born 1961 to 1963 (a few months less) is not covered.
fn past_reference_age(dob: NaiveDate, on_date: NaiveDate) -> bool {
    let months = |d: NaiveDate| d.year() * 12 + d.month0() as i32;
    months(on_date) > months(dob) + 65 * 12
}

/// BVG savings plus risk rate in percent, zero when not compulsorily insured:
/// risk starts with the year of the 18th birthday, savings with the 25th.
pub fn bvg_total_rate(
    dob: NaiveDate,
    run_date: NaiveDate,
    settings: &payroll_setting::Model,
) -> Decimal {
    let age = calendar_age(dob, run_date);
    if age < 18 || past_reference_age(dob, run_date) {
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

fn round2(d: Decimal) -> Decimal {
    d.round_dp(2)
}
