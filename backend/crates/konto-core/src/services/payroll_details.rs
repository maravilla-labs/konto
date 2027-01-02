//! How the figures of a payroll line came about. Stored with the line, so that
//! somebody can check it later, and so that later months know the year so far.

use konto_common::error::AppError;
use rust_decimal::Decimal;

use super::payroll_amounts::Amounts;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Salary that one insurance counts, up to its yearly ceiling.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct InsuredSalary {
    /// Salary of this month before the ceiling.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub salary: Decimal,
    /// Insured days, 30 for a whole month.
    pub days: i32,
    /// The most that can be insured this month.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub limit: Decimal,
    /// What contributions are paid on.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub basis: Decimal,
}

/// The 13th salary paid with this line.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Thirteenth {
    /// Monthly salaries of the year that it is worked out from.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub salaries: Decimal,
    /// First and last month of these salaries.
    pub from_month: i32,
    pub to_month: i32,
    /// Paid earlier in the year.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub already_paid: Decimal,
    /// A twelfth of the salaries, without what was already paid.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub calculated: Decimal,
    /// What is paid now.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub amount: Decimal,
    /// Part of the amount for the time up to the reference age.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub before_reference_age: Decimal,
    /// The amount was set by hand.
    pub fixed: bool,
    /// Set by hand as the 13th salary of the year before.
    #[serde(default)]
    pub previous_year: bool,
}

/// Contributions to AHV/IV/EO after the reference age.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct AfterReferenceAge {
    /// The employee pays on the whole salary.
    pub waived: bool,
    /// Salary of this month for work after the reference age.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub salary: Decimal,
    /// Free of contributions this month. Can differ from a twelfth of the year,
    /// because the allowance counts for the whole year.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub allowance: Decimal,
}

/// Something the user should look at. The text belongs to the user interface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct PayrollNotice {
    /// `thirteenth_undecided`, `thirteenth_overpaid`, `earlier_months_missing`,
    /// `withholding_rate`, `withholding_allowance`, `allowance_from_now`, `waiver_next_year`, `sex_missing`,
    /// `leave_ahv_minimum`, `leave_accident`, `leave_allowance_stops` or `employee_owes`.
    pub code: String,
    /// Months the notice is about.
    #[serde(default)]
    pub months: Vec<i32>,
    #[serde(default, with = "optional_number")]
    #[schema(value_type = Option<f64>)]
    pub amount: Option<Decimal>,
}

impl PayrollNotice {
    pub fn new(code: &str) -> Self {
        Self { code: code.into(), months: vec![], amount: None }
    }
}

/// The difference of one earlier month, settled with a salary.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct SettledCorrection {
    pub id: String,
    pub year: i32,
    pub month: i32,
    pub difference: Amounts,
    /// Part of the gross difference that is 13th salary.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub thirteenth: Decimal,
    /// Withholding tax rate the difference was calculated with, if taxed.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub withholding_rate: Option<Decimal>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct PayrollLineDetails {
    /// Corrections of earlier months paid with this salary. Their amounts are not
    /// in the other figures of the line, only in what is paid out.
    #[serde(default)]
    pub corrections: Vec<SettledCorrection>,
    /// No salary this month: the line only settles corrections.
    #[serde(default)]
    pub correction_only: bool,
    /// Taken off the pay for what the employee owed from earlier months.
    #[serde(default, with = "number")]
    #[schema(value_type = f64)]
    pub set_off: Decimal,
    /// Salary of a whole month at the given percentage.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub monthly_salary: Decimal,
    /// Salary for this month without the 13th.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub base_salary: Decimal,
    /// Paid days of the month, out of `month_days`.
    pub paid_days: i32,
    pub month_days: i32,
    /// Insured days, out of 30.
    pub insured_days: i32,
    pub thirteenth: Option<Thirteenth>,
    /// Missing until the month after the reference age.
    pub after_reference_age: Option<AfterReferenceAge>,
    /// Salary with contributions to AHV/IV/EO and to the family allowances office.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub ahv_basis: Decimal,
    pub alv: InsuredSalary,
    pub uvg: InsuredSalary,
    /// The ceilings were worked out for the year so far, not for this month only.
    pub ceilings_for_year: bool,
    /// Insured salary per year in the pension fund.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub bvg_salary: Decimal,
    /// Rate of the pension fund in percent, employee and employer together.
    #[serde(with = "number")]
    #[schema(value_type = f64)]
    pub bvg_rate: Decimal,
    /// Income with withholding tax: salary and child allowances. Zero without the tax.
    #[serde(default, with = "number")]
    #[schema(value_type = f64)]
    pub withholding_basis: Decimal,
    pub notices: Vec<PayrollNotice>,
}

impl PayrollLineDetails {
    pub fn read(stored: Option<&str>) -> Option<Self> {
        serde_json::from_str(stored?).ok()
    }

    pub fn write(&self) -> Result<String, AppError> {
        serde_json::to_string(self).map_err(|e| AppError::Internal(e.to_string()))
    }

    pub fn thirteenth_amount(&self) -> Decimal {
        self.thirteenth.as_ref().map(|t| t.amount).unwrap_or_default()
    }

    /// The 13th salary of this line without one paid for the year before.
    pub fn thirteenth_of_the_year(&self) -> Decimal {
        self.thirteenth.as_ref().filter(|t| !t.previous_year).map(|t| t.amount).unwrap_or_default()
    }

    /// An ordinary month needs no explanation on the payslip.
    pub fn is_ordinary(&self) -> bool {
        self.insured_days == 30
            && self.paid_days == self.month_days
            && self.thirteenth_amount().is_zero()
    }
}

/// Amounts as plain numbers with at most four decimals.
pub(super) mod number {
    use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Decimal, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_f64(value.to_f64().unwrap_or(0.0))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Decimal, D::Error> {
        let value = f64::deserialize(from)?;
        Decimal::from_f64(value)
            .map(|d| d.round_dp(4))
            .ok_or_else(|| serde::de::Error::custom("not an amount"))
    }
}

mod optional_number {
    use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<Decimal>, to: S) -> Result<S::Ok, S::Error> {
        match value.and_then(|d| d.to_f64()) {
            Some(number) => to.serialize_some(&number),
            None => to.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Decimal>, D::Error> {
        Ok(Option::<f64>::deserialize(from)?.and_then(Decimal::from_f64).map(|d| d.round_dp(4)))
    }
}
