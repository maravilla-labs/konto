//! Sends a document email to the user for a look, never to the customer.

use axum::extract::{Extension, Path, State};
use axum::Json;
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::test_mail;
use serde::Deserialize;
use utoipa::ToSchema;

use crate::state::AppState;

#[derive(Deserialize, ToSchema)]
pub struct TestMailRequest {
    /// One address; the signed-in user's own without it.
    pub to: Option<String>,
    /// For the reminder of this level instead of the invoice email.
    pub dunning_level_id: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/invoices/{id}/test-email", tag = "invoices",
    params(("id" = String, Path, description = "Invoice id")),
    request_body = TestMailRequest, responses((status = 200, description = "Sent")))]
pub async fn send_invoice_test(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(request): Json<TestMailRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    let to = request.to.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| claims.email.clone());
    test_mail::send(&state.db, &id, request.dunning_level_id.as_deref(), &to, &claims.sub).await?;
    let detail = serde_json::json!({ "to": to.trim() }).to_string();
    AuditService::log(&state.db, Some(&claims.sub), "test_email", "invoice", Some(&id), None, Some(&detail)).await?;
    Ok(Json(serde_json::json!({ "sent_to": to.trim() })))
}
