use konto_core::services::payroll_amounts::Amounts;
use konto_core::services::payroll_basis::Change;
use konto_core::services::payroll_correction::CorrectionRow;
use konto_core::services::payroll_details::PayrollNotice;
use konto_db::entities::payroll_correction;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PreviewQuery {
    /// Year and month of the approved run to calculate again.
    pub year: i32,
    pub month: i32,
    pub employee_id: Option<String>,
    /// Salary of that month at the employment percentage, if it was wrong. Needs
    /// `employee_id`.
    pub monthly_salary: Option<f64>,
    /// What to take from today instead of from that month: `salary`, `children`,
    /// `withholding_tax`, `insurances`, `rates`, separated by commas.
    pub use_today: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CorrectionPayment {
    /// The next salary run.
    pub year: i32,
    pub month: i32,
    pub amounts: Amounts,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CorrectionRowResponse {
    pub changes: Vec<Change>,
    /// What the difference comes to in the salary that settles it.
    pub payment: Option<CorrectionPayment>,
    /// The rates used for a run from before Konto kept them.
    pub rates_to_confirm: Option<String>,
    pub employee_id: String,
    pub employee_name: String,
    pub monthly_salary: f64,
    pub old: Amounts,
    pub new: Amounts,
    pub difference: Amounts,
    pub notices: Vec<PayrollNotice>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCorrectionRequest {
    pub year: i32,
    pub month: i32,
    pub employee_id: String,
    pub monthly_salary: Option<f64>,
    /// The difference in pay as the preview showed it.
    pub payout_difference: f64,
    /// As `use_today` of the preview.
    pub use_today: Option<String>,
    /// The user has seen `rates_to_confirm` and they applied in that month.
    #[serde(default)]
    pub rates_confirmed: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CorrectionResponse {
    pub id: String,
    pub employee_id: String,
    pub year: i32,
    pub month: i32,
    pub reason: Option<String>,
    pub old: Amounts,
    pub difference: Amounts,
    /// The run that paid it. Empty while open.
    pub settled_run_id: Option<String>,
    pub created_at: String,
}

impl From<CorrectionRow> for CorrectionRowResponse {
    fn from(row: CorrectionRow) -> Self {
        Self {
            employee_id: row.employee_id,
            employee_name: row.employee_name,
            monthly_salary: row.monthly_salary.to_f64().unwrap_or(0.0),
            old: row.old,
            new: row.new,
            difference: row.difference,
            notices: row.notices,
            changes: row.changes,
            payment: row.payment.map(|p| CorrectionPayment { year: p.year, month: p.month, amounts: p.amounts }),
            rates_to_confirm: row.rates_to_confirm,
        }
    }
}

impl From<payroll_correction::Model> for CorrectionResponse {
    fn from(c: payroll_correction::Model) -> Self {
        Self {
            old: serde_json::from_str(&c.old_amounts).unwrap_or_default(),
            difference: serde_json::from_str(&c.difference).unwrap_or_default(),
            id: c.id,
            employee_id: c.employee_id,
            year: c.year,
            month: c.month,
            reason: c.reason,
            settled_run_id: c.settled_run_id,
            created_at: c.created_at.to_string(),
        }
    }
}

/// What one employee still owes from earlier salaries.
#[derive(Debug, Deserialize, ToSchema)]
pub struct RepaymentRequest {
    /// The day the money arrived, as `YYYY-MM-DD`.
    pub paid_on: chrono::NaiveDate,
    /// The ledger account of the bank or cash that received it.
    pub account_id: String,
    pub amount: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PayrollDebtResponse {
    pub employee_id: String,
    pub amount: f64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetOffRequest {
    /// Taken off the pay in this run. Empty takes nothing off.
    pub amount: Option<f64>,
}
