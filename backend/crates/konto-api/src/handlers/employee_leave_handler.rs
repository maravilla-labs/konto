use axum::extract::{Path, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::employee_leave_service::EmployeeLeaveService;

use crate::dto::employee_leave::*;
use crate::state::AppState;

#[utoipa::path(
    get, path = "/api/v1/employees/{id}/leaves",
    params(("id" = String, Path, description = "Employee")),
    responses((status = 200, body = Vec<EmployeeLeaveResponse>)),
    security(("bearer" = [])),
    tag = "employees"
)]
pub async fn list_employee_leaves(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<EmployeeLeaveResponse>>, AppError> {
    let leaves = EmployeeLeaveService::list(&state.db, &id).await?;
    Ok(Json(leaves.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post, path = "/api/v1/employees/{id}/leaves",
    params(("id" = String, Path, description = "Employee")),
    request_body = CreateEmployeeLeaveRequest,
    responses((status = 200, body = EmployeeLeaveResponse)),
    security(("bearer" = [])),
    tag = "employees"
)]
pub async fn create_employee_leave(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<CreateEmployeeLeaveRequest>,
) -> Result<Json<EmployeeLeaveResponse>, AppError> {
    let bvg = body.bvg_continues.unwrap_or(true);
    let leave = EmployeeLeaveService::create(&state.db, &id, body.start_date, body.end_date, bvg).await?;
    let new_vals = serde_json::json!({ "from": leave.start_date, "to": leave.end_date }).to_string();
    let _ = AuditService::log(
        &state.db, Some(&claims.sub), "create", "employee_leave",
        Some(&leave.id), None, Some(&new_vals),
    ).await;
    Ok(Json(leave.into()))
}

#[utoipa::path(
    delete, path = "/api/v1/employees/{id}/leaves/{leave_id}",
    params(("id" = String, Path, description = "Employee"), ("leave_id" = String, Path, description = "Leave")),
    responses((status = 200)),
    security(("bearer" = [])),
    tag = "employees"
)]
pub async fn delete_employee_leave(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((id, leave_id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    EmployeeLeaveService::delete(&state.db, &id, &leave_id).await?;
    let _ = AuditService::log(
        &state.db, Some(&claims.sub), "delete", "employee_leave", Some(&leave_id), None, None,
    ).await;
    Ok(Json(serde_json::json!({ "deleted": true })))
}
