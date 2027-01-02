//! What a payroll line was calculated with: the rates and the data of the person.
//! A month is corrected with these, not with what holds today.

use konto_db::entities::{employee, payroll_run_line, payroll_setting};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::payroll_details::PayrollLineDetails;

/// What can be taken from today instead, for a correction.
pub const GROUPS: [&str; 5] = ["salary", "children", "withholding_tax", "insurances", "rates"];

macro_rules! person {
    ($($group:literal: $($field:ident: $type:ty),+;)+) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        pub struct Person {
            $($(pub $field: $type,)+)+
        }

        impl Person {
            pub fn of(e: &employee::Model) -> Self {
                Self { $($($field: e.$field.clone(),)+)+ }
            }

            /// Set the person back to these values, except the groups taken from today.
            fn apply(&self, e: &mut employee::Model, today: &[String]) {
                $(
                    if !today.iter().any(|g| g == $group) {
                        $(e.$field = self.$field.clone();)+
                    }
                )+
            }

            fn fields(group: &str) -> &'static [&'static str] {
                match group {
                    $($group => &[$(stringify!($field)),+],)+
                    _ => &[],
                }
            }
        }
    };
}

person!(
    "salary": gross_monthly_salary: Decimal, employment_percentage: Decimal, annual_salary_13th: bool;
    "children": has_children: bool, number_of_children: i32, child_allowance_amount: Decimal;
    "withholding_tax": is_quellensteuer: bool, quellensteuer_tariff: Option<String>, quellensteuer_rate: Option<Decimal>;
    "insurances": ahv_allowance_waived: bool, bvg_insured: bool, bvg_after_reference_rate: Option<Decimal>,
        uvg_insured: bool, ktg_insured: bool;
);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineBasis {
    pub person: Person,
    pub rates: payroll_setting::Model,
}

/// Something that differs from how the month was calculated.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Change {
    /// `salary`, `children`, `withholding_tax`, `insurances`, `rates` or `days`.
    pub code: String,
    /// The datum of the person that differs.
    pub field: Option<String>,
    pub then: String,
    pub now: String,
    /// The value of today is used. `days` follow the dates of leave and employment.
    pub applied: bool,
}

impl Person {
    pub fn withholding_rate(&self) -> Option<Decimal> {
        self.quellensteuer_rate.filter(|_| self.is_quellensteuer)
    }
}

impl LineBasis {
    pub fn read(stored: Option<&str>) -> Option<Self> {
        serde_json::from_str(stored?).ok()
    }

    /// For a line from before Konto kept the basis: what its amounts tell, and
    /// today's values for the rest. The rates have to be confirmed.
    pub fn derived(line: &payroll_run_line::Model, now: &employee::Model, rates: &payroll_setting::Model) -> Self {
        let mut person = Person::of(now);
        let details = PayrollLineDetails::read(line.details.as_deref());
        person.gross_monthly_salary = details.map_or(line.gross_salary, |d| d.monthly_salary);
        person.employment_percentage = Decimal::from(100);
        person.has_children = !line.child_allowance.is_zero();
        person.number_of_children = i32::from(person.has_children);
        person.child_allowance_amount = line.child_allowance;
        let taxed = line.gross_salary + line.child_allowance;
        person.is_quellensteuer = !line.quellensteuer.is_zero() && !taxed.is_zero();
        person.quellensteuer_rate = person
            .is_quellensteuer
            .then(|| (line.quellensteuer * Decimal::from(100) / taxed).round_dp(4));
        person.bvg_insured = !(line.bvg_employee + line.bvg_employer).is_zero();
        person.uvg_insured = !(line.nbu_employee + line.bu_employer).is_zero();
        person.ktg_insured = !(line.ktg_employee + line.ktg_employer).is_zero();
        Self { person, rates: rates.clone() }
    }

    /// The person and the rates to calculate the month again with.
    pub fn for_correction(
        &self,
        now: &employee::Model,
        rates_now: &payroll_setting::Model,
        today: &[String],
    ) -> (employee::Model, Self) {
        let mut then = now.clone();
        self.person.apply(&mut then, today);
        let rates = if today.iter().any(|g| g == "rates") { rates_now } else { &self.rates };
        let basis = Self { person: Person::of(&then), rates: rates.clone() };
        (then, basis)
    }

    pub fn changes(&self, now: &employee::Model, rates_now: &payroll_setting::Model, today: &[String]) -> Vec<Change> {
        let then = serde_json::to_value(&self.person).unwrap_or_default();
        let current = serde_json::to_value(Person::of(now)).unwrap_or_default();
        let change = |code: &str, field: Option<&str>, then: String, now: String| Change {
            code: code.into(),
            field: field.map(String::from),
            then,
            now,
            applied: today.iter().any(|g| g == code),
        };
        let mut changes = vec![];
        for group in GROUPS {
            for field in Person::fields(group) {
                let (old, new) = (shown(&then[*field]), shown(&current[*field]));
                if old != new {
                    changes.push(change(group, Some(field), old, new));
                }
            }
        }
        let (old, new) = (rate_text(&self.rates), rate_text(rates_now));
        if old != new {
            changes.push(change("rates", None, old, new));
        }
        changes
    }
}

/// A value as text: numbers without trailing zeros, `yes`, `no` or a dash.
fn shown(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "–".into(),
        serde_json::Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        serde_json::Value::String(text) => text.parse::<Decimal>().map_or_else(|_| text.clone(), |d| d.normalize().to_string()),
        other => other.to_string(),
    }
}

/// The rates a user compares, in the order of a payslip.
pub fn rate_text(s: &payroll_setting::Model) -> String {
    let n = |d: Decimal| d.normalize();
    format!(
        "AHV/IV/EO {}+{} %, ALV {}+{} % ({}), NBU {} %, BU {} % ({}), KTG {}+{} %, FAK {} %, \
         BVG {}/{}/{}/{}+{} %, AHV {}",
        n(s.ahv_iv_eo_rate_employee), n(s.ahv_iv_eo_rate_employer), n(s.alv_rate_employee),
        n(s.alv_rate_employer), n(s.alv_salary_cap), n(s.nbu_rate_employee), n(s.bu_rate_employer),
        n(s.uvg_max_salary), n(s.ktg_rate_employee), n(s.ktg_rate_employer), n(s.fak_rate_employer),
        n(s.bvg_rate_25_34), n(s.bvg_rate_35_44), n(s.bvg_rate_45_54), n(s.bvg_rate_55_65),
        n(s.bvg_risk_rate), n(s.ahv_allowance_year)
    )
}
