use axum::extract::{Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::pdf_payslip::PdfPayslipService;

use crate::dto::payroll_run::MyPayslipResponse;
use crate::state::AppState;

/// The caller's own payslips, newest first.
#[utoipa::path(
    get, path = "/api/v1/auth/me/payslips",
    responses((status = 200, body = Vec<MyPayslipResponse>)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn list_my_payslips(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Vec<MyPayslipResponse>>, AppError> {
    let payslips = PayrollRunService::payslips_of_user(&state.db, &claims.sub).await?;
    Ok(Json(
        payslips
            .into_iter()
            .map(|(run, employee_id)| MyPayslipResponse {
                payroll_run_id: run.id,
                employee_id,
                period_month: run.period_month,
                period_year: run.period_year,
            })
            .collect(),
    ))
}

/// Download one of the caller's own payslips.
#[utoipa::path(
    get, path = "/api/v1/auth/me/payslips/{run_id}/{employee_id}",
    responses((status = 200, content_type = "application/pdf"), (status = 404)),
    security(("bearer" = [])),
    tag = "payroll-runs"
)]
pub async fn download_my_payslip(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((run_id, employee_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let own = PayrollRunService::payslips_of_user(&state.db, &claims.sub)
        .await?
        .iter()
        .any(|(run, employee)| run.id == run_id && *employee == employee_id);
    if !own {
        return Err(AppError::NotFound("Payslip not found".to_string()));
    }
    let pdf = PdfPayslipService::generate(&state.db, &run_id, &employee_id).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"payslip.pdf\""),
        ],
        pdf,
    ))
}
