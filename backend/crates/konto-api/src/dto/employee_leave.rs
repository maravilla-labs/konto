use konto_db::entities::employee_leave;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct EmployeeLeaveResponse {
    pub id: String,
    pub employee_id: String,
    /// First day without pay.
    pub start_date: String,
    /// Last day without pay.
    pub end_date: String,
    pub bvg_continues: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateEmployeeLeaveRequest {
    pub start_date: chrono::NaiveDate,
    pub end_date: chrono::NaiveDate,
    /// Pension fund contributions go on during the leave. Default true.
    pub bvg_continues: Option<bool>,
}

impl From<employee_leave::Model> for EmployeeLeaveResponse {
    fn from(leave: employee_leave::Model) -> Self {
        Self {
            id: leave.id,
            employee_id: leave.employee_id,
            start_date: leave.start_date.to_string(),
            end_date: leave.end_date.to_string(),
            bvg_continues: leave.bvg_continues,
        }
    }
}
