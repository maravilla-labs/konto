use axum::extract::{Multipart, Path, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::einvoice::receive::{self, Received};
use konto_core::services::einvoice::EInvoice;

use crate::state::AppState;

fn unreadable(e: impl std::fmt::Display) -> AppError {
    AppError::Validation(format!("The upload cannot be read: {e}"))
}

/// Reads an XRechnung or ZUGFeRD file into a pending expense and keeps the file.
#[utoipa::path(
    post, path = "/api/v1/expenses/e-invoice",
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn receive_einvoice(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    mut multipart: Multipart,
) -> Result<Json<Received>, AppError> {
    let field = multipart
        .next_field()
        .await
        .map_err(unreadable)?
        .ok_or_else(|| AppError::Validation("No file uploaded".into()))?;
    let name = crate::files::clean_name(field.file_name().unwrap_or("invoice.xml"));
    let data = field.bytes().await.map_err(unreadable)?;
    let received = receive::receive(&state.db, state.storage.as_ref(), &name, &data, &claims.sub).await?;
    AuditService::log(
        &state.db, Some(&claims.sub), "receive_einvoice", "expense",
        Some(&received.expense_id), None, None,
    )
    .await?;
    Ok(Json(received))
}

/// The e-invoice behind an expense, readable; `null` if there is none.
#[utoipa::path(
    get, path = "/api/v1/expenses/{id}/e-invoice",
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn expense_einvoice(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Option<EInvoice>>, AppError> {
    Ok(Json(receive::of_expense(&state.db, state.storage.as_ref(), &id).await?))
}
