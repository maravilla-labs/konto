use axum::extract::{Path, State};
use axum::Json;
use base64::{engine::general_purpose::STANDARD, Engine};
use konto_common::error::AppError;
use konto_core::services::pdf_invoice::PdfInvoiceService;

use crate::dto::invoice::InvoicePreviewResponse;
use crate::state::AppState;

/// More pages are rarely looked at and make the answer large.
const PAGES: usize = 3;

#[utoipa::path(
    get, path = "/api/v1/invoices/{id}/preview",
    responses((status = 200, body = InvoicePreviewResponse)),
    security(("bearer" = []))
)]
pub async fn preview_invoice(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<InvoicePreviewResponse>, AppError> {
    let (pages, page_count) = PdfInvoiceService::preview(&state.db, &id, PAGES).await?;
    let pages = pages.iter().map(|png| STANDARD.encode(png)).collect();
    Ok(Json(InvoicePreviewResponse { page_count, pages }))
}
