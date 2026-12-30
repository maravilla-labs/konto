//! What invoices still have open, reminder fees and the look at overdue ones.

use axum::extract::{Path, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::invoice_balance::{balance, Balance};
use konto_core::services::invoice_service::InvoiceService;
use konto_core::services::{credit_note_workflow, dunning_pending, open_sums, reminder_fee};
use serde_json::{json, Value};

use crate::state::AppState;

#[utoipa::path(get, path = "/api/v1/invoices/{id}/balance", responses((status = 200)), security(("bearer" = [])))]
pub async fn invoice_balance(State(state): State<AppState>, Path(id): Path<String>) -> Result<Json<Balance>, AppError> {
    let invoice = InvoiceService::get_invoice_model(&state.db, &id).await?;
    Ok(Json(balance(&state.db, &invoice).await?))
}

#[utoipa::path(post, path = "/api/v1/invoices/{id}/waive-fees", responses((status = 200)), security(("bearer" = [])))]
pub async fn waive_fees(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    let waived = json!({ "waived": reminder_fee::waive(&state.db, &id, &claims.sub).await? });
    AuditService::log(&state.db, Some(&claims.sub), "waive_fees", "invoice", Some(&id), None, Some(&waived.to_string())).await?;
    Ok(Json(waived))
}

#[utoipa::path(get, path = "/api/v1/dunning/pending", responses((status = 200)), security(("bearer" = [])))]
pub async fn pending_reminders(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!({
        "confirmed": dunning_pending::confirmed(&state.db).await?,
        "invoices": dunning_pending::list(&state.db).await?,
    })))
}

#[utoipa::path(post, path = "/api/v1/dunning/confirm", responses((status = 200)), security(("bearer" = [])))]
pub async fn confirm_reminders(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    dunning_pending::confirm(&state.db, &claims.sub).await?;
    Ok(Json(json!({ "confirmed": true })))
}

#[utoipa::path(get, path = "/api/v1/credit-notes/affected-invoices", responses((status = 200)), security(("bearer" = [])))]
pub async fn affected_invoices(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let found = credit_note_workflow::affected_invoices(&state.db).await?;
    let rows: Vec<Value> = found.into_iter().map(|(invoice, balance)| json!({
        "invoice_id": invoice.id,
        "invoice_number": invoice.invoice_number,
        "status": invoice.status,
        "total": balance.total,
        "credited": balance.credited,
        "open": balance.open,
    })).collect();
    Ok(Json(json!(rows)))
}

/// Sets the status that follows from the credit notes, once somebody has looked.
#[utoipa::path(post, path = "/api/v1/credit-notes/affected-invoices/{id}/settle", responses((status = 200)), security(("bearer" = [])))]
pub async fn settle_affected(State(state): State<AppState>, Path(id): Path<String>) -> Result<Json<Value>, AppError> {
    credit_note_workflow::settle_invoice(&state.db, Some(&id)).await?;
    Ok(Json(json!({ "settled": true })))
}

#[utoipa::path(get, path = "/api/v1/open-items/by-currency", responses((status = 200)), security(("bearer" = [])))]
pub async fn open_by_currency(State(state): State<AppState>) -> Result<Json<Vec<open_sums::CurrencySum>>, AppError> {
    Ok(Json(open_sums::by_currency(&state.db).await?))
}
