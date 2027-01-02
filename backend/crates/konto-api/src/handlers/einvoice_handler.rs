use axum::extract::{Multipart, Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::einvoice::receive::{self, Received};
use konto_core::services::einvoice::EInvoice;
use serde::Deserialize;
use utoipa::ToSchema;
use konto_core::services::issued_document_service::{self, Document};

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

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConfirmIban {
    /// The IBAN the person compared
    pub iban: String,
}

/// Confirms the IBAN an e-invoice brought. Only a person may: API keys, and with
/// them assistants, are refused.
#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/confirm-iban",
    request_body = ConfirmIban,
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn confirm_iban(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<ConfirmIban>,
) -> Result<(), AppError> {
    let iban = receive::confirm_iban(&state.db, &id, &body.iban, &claims.sub).await?;
    AuditService::log(
        &state.db, Some(&claims.sub), "confirm_iban", "expense", Some(&id), None,
        Some(&serde_json::json!({ "iban": iban }).to_string()),
    )
    .await?;
    Ok(())
}

fn xml_file(name: &str, xml: Vec<u8>) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/xml".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}.xml\"")),
        ],
        xml,
    )
}

/// An issued invoice of a German company as XRechnung (CII).
#[utoipa::path(
    get, path = "/api/v1/invoices/{id}/xrechnung",
    responses((status = 200, content_type = "application/xml")),
    security(("bearer" = []))
)]
pub async fn invoice_xrechnung(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let xml = issued_document_service::pdf(&state.db, Document::InvoiceXml, &id, false).await?;
    Ok(xml_file("xrechnung", xml))
}

/// An issued credit note of a German company as XRechnung (CII).
#[utoipa::path(
    get, path = "/api/v1/credit-notes/{id}/xrechnung",
    responses((status = 200, content_type = "application/xml")),
    security(("bearer" = []))
)]
pub async fn credit_note_xrechnung(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let xml = issued_document_service::pdf(&state.db, Document::CreditNoteXml, &id, false).await?;
    Ok(xml_file("xrechnung-gutschrift", xml))
}
