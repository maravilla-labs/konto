use axum::extract::{Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::expense_payment_service::{ExpensePaymentService, ExportRequest};

use crate::dto::expense::ExpenseResponse;
use crate::dto::expense_payment::*;
use crate::state::AppState;

/// List approved, unpaid expenses with their payment details.
#[utoipa::path(
    get, path = "/api/v1/expense-payments",
    responses((status = 200, body = Vec<OpenPaymentResponse>)),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn list_open_payments(
    State(state): State<AppState>,
) -> Result<Json<Vec<OpenPaymentResponse>>, AppError> {
    let open = ExpensePaymentService::list_open(&state.db).await?;
    Ok(Json(open.into_iter().map(OpenPaymentResponse::from).collect()))
}

/// Set the IBAN and reference of one bill, also after its approval.
#[utoipa::path(
    put, path = "/api/v1/expenses/{id}/payment-details",
    request_body = PaymentDetailsRequest,
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn update_payment_details(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<PaymentDetailsRequest>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let old = ExpenseResponse::from(ExpenseService::get_expense_model(&state.db, &id).await?);
    let exp = ExpensePaymentService::set_details(
        &state.db, &id, body.payee_iban.as_deref(), body.payment_reference.as_deref(),
    )
    .await?;
    let resp = ExpenseResponse::from(exp);
    AuditService::log(
        &state.db, Some(&claims.sub), "update_payment_details", "expense",
        Some(&id), serde_json::to_string(&old).ok().as_deref(),
        serde_json::to_string(&resp).ok().as_deref(),
    )
    .await?;
    Ok(Json(resp))
}

/// Write the selected expenses into one pain.001 file. They stay unpaid.
#[utoipa::path(
    post, path = "/api/v1/expense-payments/export",
    request_body = ExportPaymentsRequest,
    responses(
        (status = 200, description = "pain.001 XML file", content_type = "application/xml"),
        (status = 409, description = "Exported before or IBAN not the approved one, and not confirmed"),
    ),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn export_payments(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<ExportPaymentsRequest>,
) -> Result<impl IntoResponse, AppError> {
    let execution_date = chrono::NaiveDate::parse_from_str(&body.execution_date, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("Invalid payment date".into()))?;
    let expenses = serde_json::to_string(&body.expense_ids).ok();
    let file = ExpensePaymentService::export(
        &state.db,
        ExportRequest {
            expense_ids: body.expense_ids,
            bank_account_id: body.bank_account_id,
            execution_date,
            repeat_confirmed: body.repeat_confirmed,
            confirmed_ibans: body.confirmed_ibans,
        },
        &claims.sub,
    )
    .await?;

    AuditService::log(
        &state.db, Some(&claims.sub), "export_pain001", "expense",
        Some(&file.message_id), None, expenses.as_deref(),
    )
    .await?;

    let disposition = format!("attachment; filename=\"pain001_{execution_date}.xml\"");
    Ok((
        [
            (header::CONTENT_TYPE, "application/xml".to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        file.xml,
    ))
}
