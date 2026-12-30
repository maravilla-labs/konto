use konto_core::services::payroll_accrual_status::{AccrualRow, AccrualStatus};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AccrualRowResponse {
    pub employee_id: String,
    pub employee_name: String,
    /// The year the 13th salary belongs to.
    pub year: i32,
    /// Booked and not released, with the employer's contributions.
    pub booked: f64,
    /// What it should be after the approved runs.
    pub expected: f64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AccrualStatusResponse {
    /// The 13th salary is booked month by month.
    pub enabled: bool,
    pub year: Option<i32>,
    pub rows: Vec<AccrualRowResponse>,
    /// What the catch-up entry would book for `year`. Negative releases, 0 none.
    pub catch_up: f64,
}

/// Confirms the catch-up entry.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CatchUpRequest {
    /// The amount the user has seen, as `catch_up` gave it.
    pub amount: f64,
}

fn number(value: rust_decimal::Decimal) -> f64 {
    value.to_f64().unwrap_or(0.0)
}

impl From<AccrualRow> for AccrualRowResponse {
    fn from(row: AccrualRow) -> Self {
        Self {
            employee_id: row.employee_id,
            employee_name: row.employee_name,
            year: row.year,
            booked: number(row.booked.total()),
            expected: number(row.expected.total()),
        }
    }
}

impl From<AccrualStatus> for AccrualStatusResponse {
    fn from(status: AccrualStatus) -> Self {
        Self {
            catch_up: number(status.catch_up()),
            enabled: status.enabled,
            year: status.year,
            rows: status.rows.into_iter().map(Into::into).collect(),
        }
    }
}
