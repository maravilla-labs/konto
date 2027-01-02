use axum::extract::{Multipart, Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::expense_receipt_service::ExpenseReceiptService;
use serde::Serialize;
use utoipa::ToSchema;

use crate::files::{disposition, uploaded};
use crate::state::AppState;

use super::expense_handler::check_own_expense;

/// Like [`check_own_expense`], starting from the id of a receipt.
async fn check_own_receipt(
    state: &AppState,
    claims: &Claims,
    id: &str,
    pending: bool,
) -> Result<(), AppError> {
    let missing = || AppError::NotFound("Receipt not found".to_string());
    let receipt = ExpenseReceiptService::find(&state.db, id).await?;
    match check_own_expense(state, claims, &receipt.expense_id, pending).await {
        Err(AppError::NotFound(_)) => Err(missing()),
        other => other,
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExpenseReceiptResponse {
    pub id: String,
    pub expense_id: String,
    pub line_id: Option<String>,
    pub file_name: String,
    pub file_size: i64,
    pub mime_type: String,
    pub uploaded_at: String,
}

impl From<konto_db::entities::expense_receipt::Model> for ExpenseReceiptResponse {
    fn from(m: konto_db::entities::expense_receipt::Model) -> Self {
        Self {
            id: m.id,
            expense_id: m.expense_id,
            line_id: m.line_id,
            file_name: m.file_name,
            file_size: m.file_size,
            mime_type: m.mime_type,
            uploaded_at: m.uploaded_at.to_rfc3339(),
        }
    }
}

#[utoipa::path(
    get, path = "/api/v1/expenses/{id}/receipts",
    responses((status = 200, body = Vec<ExpenseReceiptResponse>)),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn list_receipts(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(expense_id): Path<String>,
) -> Result<Json<Vec<ExpenseReceiptResponse>>, AppError> {
    check_own_expense(&state, &claims, &expense_id, false).await?;
    let receipts = ExpenseReceiptService::list_by_expense(&state.db, &expense_id).await?;
    let data = receipts.into_iter().map(ExpenseReceiptResponse::from).collect();
    Ok(Json(data))
}

/// Multipart form with the field `file`, up to 10 MB.
#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/receipts",
    responses((status = 200, body = ExpenseReceiptResponse)),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn upload_receipt(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(expense_id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<ExpenseReceiptResponse>, AppError> {
    check_own_expense(&state, &claims, &expense_id, true).await?;
    let file = uploaded(&mut multipart).await?;

    let receipt = ExpenseReceiptService::upload(
        &state.db,
        state.storage.as_ref(),
        &expense_id,
        &file.name,
        &file.data,
        file.mime,
    )
    .await?;

    AuditService::log(
        &state.db, Some(&claims.sub), "create", "expense_receipt",
        Some(&receipt.id), None, None,
    )
    .await?;

    Ok(Json(ExpenseReceiptResponse::from(receipt)))
}

#[utoipa::path(
    get, path = "/api/v1/expenses/receipts/{id}/download",
    responses((status = 200, content_type = "application/octet-stream")),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn download_receipt(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    check_own_receipt(&state, &claims, &id, false).await?;
    let (receipt, data) =
        ExpenseReceiptService::download(&state.db, state.storage.as_ref(), &id).await?;

    Ok((
        [
            (header::CONTENT_TYPE, receipt.mime_type),
            (
                header::CONTENT_DISPOSITION,
                disposition("attachment", &receipt.file_name),
            ),
        ],
        data,
    ))
}

#[utoipa::path(
    delete, path = "/api/v1/expenses/receipts/{id}",
    responses((status = 204)),
    security(("bearer" = [])),
    tag = "expenses"
)]
pub async fn delete_receipt(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<(), AppError> {
    check_own_receipt(&state, &claims, &id, true).await?;
    ExpenseReceiptService::delete(&state.db, state.storage.as_ref(), &id).await?;

    AuditService::log(
        &state.db, Some(&claims.sub), "delete", "expense_receipt",
        Some(&id), None, None,
    )
    .await?;

    Ok(())
}
