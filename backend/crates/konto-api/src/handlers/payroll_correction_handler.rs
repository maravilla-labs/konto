use axum::extract::{Path, Query, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::payroll_correction::PayrollCorrectionService;
use konto_core::services::payroll_debt;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use rust_decimal::Decimal;

use crate::dto::payroll_correction::*;
use crate::state::AppState;

fn amount(value: f64) -> Result<Decimal, AppError> {
    Decimal::from_f64(value)
        .map(|d| d.round_dp(2))
        .ok_or_else(|| AppError::BadRequest("Invalid amount".into()))
}

#[utoipa::path(
    get, path = "/api/v1/payroll-corrections",
    responses((status = 200, body = Vec<CorrectionResponse>)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn list_payroll_corrections(
    State(state): State<AppState>,
) -> Result<Json<Vec<CorrectionResponse>>, AppError> {
    let all = PayrollCorrectionService::list(&state.db).await?;
    Ok(Json(all.into_iter().map(Into::into).collect()))
}

/// Calculate an approved month again without saving anything.
#[utoipa::path(
    get, path = "/api/v1/payroll-corrections/preview",
    params(PreviewQuery),
    responses((status = 200, body = Vec<CorrectionRowResponse>)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn preview_payroll_correction(
    State(state): State<AppState>,
    Query(q): Query<PreviewQuery>,
) -> Result<Json<Vec<CorrectionRowResponse>>, AppError> {
    let salary = q.monthly_salary.map(amount).transpose()?;
    let rows = PayrollCorrectionService::preview(&state.db, q.year, q.month, q.employee_id.as_deref(), salary).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

/// Keep a difference for the next salary.
#[utoipa::path(
    post, path = "/api/v1/payroll-corrections",
    request_body = CreateCorrectionRequest,
    responses((status = 200, body = CorrectionResponse)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn create_payroll_correction(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CreateCorrectionRequest>,
) -> Result<Json<CorrectionResponse>, AppError> {
    let salary = body.monthly_salary.map(amount).transpose()?;
    let made = PayrollCorrectionService::confirm(
        &state.db, body.year, body.month, &body.employee_id, salary,
        amount(body.payout_difference)?, body.reason, &claims.sub,
    )
    .await?;
    let new_vals = serde_json::json!({ "year": made.year, "month": made.month, "payout_difference": body.payout_difference }).to_string();
    let _ = AuditService::log(
        &state.db, Some(&claims.sub), "create", "payroll_correction",
        Some(&made.id), None, Some(&new_vals),
    )
    .await;
    Ok(Json(made.into()))
}

#[utoipa::path(
    delete, path = "/api/v1/payroll-corrections/{correction_id}",
    params(("correction_id" = String, Path, description = "Correction")),
    responses((status = 200)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn delete_payroll_correction(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    PayrollCorrectionService::delete(&state.db, &id).await?;
    let _ = AuditService::log(
        &state.db, Some(&claims.sub), "delete", "payroll_correction", Some(&id), None, None,
    )
    .await;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

#[utoipa::path(
    get, path = "/api/v1/payroll-debts",
    responses((status = 200, body = Vec<PayrollDebtResponse>)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn list_payroll_debts(
    State(state): State<AppState>,
) -> Result<Json<Vec<PayrollDebtResponse>>, AppError> {
    let owed = payroll_debt::outstanding(&state.db).await?;
    Ok(Json(owed
        .into_iter()
        .map(|(employee_id, amount)| PayrollDebtResponse { employee_id, amount: amount.to_f64().unwrap_or(0.0) })
        .collect()))
}
