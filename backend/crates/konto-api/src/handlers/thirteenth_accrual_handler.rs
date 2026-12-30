use axum::extract::State;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::payroll_accrual_status;
use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;

use crate::dto::thirteenth_accrual::*;
use crate::state::AppState;

/// What the books hold for the 13th salary, and what is missing.
#[utoipa::path(
    get, path = "/api/v1/thirteenth-accrual",
    responses((status = 200, body = AccrualStatusResponse)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn get_thirteenth_accrual(
    State(state): State<AppState>,
) -> Result<Json<AccrualStatusResponse>, AppError> {
    Ok(Json(payroll_accrual_status::status(&state.db).await?.into()))
}

/// Book the missing part of the 13th salary. Posts a journal entry.
#[utoipa::path(
    post, path = "/api/v1/thirteenth-accrual/catch-up",
    request_body = CatchUpRequest,
    responses((status = 200, body = AccrualStatusResponse)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn catch_up_thirteenth_accrual(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CatchUpRequest>,
) -> Result<Json<AccrualStatusResponse>, AppError> {
    let amount = Decimal::from_f64(body.amount)
        .ok_or_else(|| AppError::BadRequest("Invalid amount".into()))?
        .round_dp(2);
    let status = payroll_accrual_status::catch_up(&state.db, amount, &claims.sub).await?;
    let new_vals = serde_json::json!({ "amount": body.amount }).to_string();
    let _ = AuditService::log(
        &state.db, Some(&claims.sub), "catch_up", "thirteenth_accrual",
        None, None, Some(&new_vals),
    ).await;
    Ok(Json(status.into()))
}
