//! What invoices still have open, reminder fees and the look at overdue ones.

use axum::extract::{Path, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::services::exchange_rate_service::ExchangeRateService;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::invoice_balance::{balance, Balance};
use konto_core::services::invoice_service::InvoiceService;
use konto_core::services::{credit_note_workflow, dunning_pending, open_sums, reminder_fee, reminder_fee_old, vat_filing};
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
    let mut rows = Vec::new();
    for (invoice, balance) in found {
        rows.push(json!({
            "invoice_id": invoice.id,
            "invoice_number": invoice.invoice_number,
            "status": invoice.status,
            "currency": ExchangeRateService::code_of(&state.db, invoice.currency_id.as_deref()).await?,
            "total": balance.total,
            "credited": balance.credited,
            "open": balance.open,
        }));
    }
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

#[utoipa::path(get, path = "/api/v1/vat-returns", responses((status = 200)), security(("bearer" = [])))]
pub async fn filed_vat_returns(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!(vat_filing::list(&state.db).await?)))
}

#[derive(serde::Deserialize, utoipa::ToSchema)]
pub struct MarkFiledRequest {
    pub from_date: chrono::NaiveDate,
    pub to_date: chrono::NaiveDate,
    /// When it was handed in.
    pub filed_on: chrono::NaiveDate,
}

#[utoipa::path(post, path = "/api/v1/vat-returns", request_body = MarkFiledRequest, responses((status = 200)), security(("bearer" = [])))]
pub async fn mark_vat_return_filed(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<MarkFiledRequest>,
) -> Result<Json<Value>, AppError> {
    let made = json!(vat_filing::mark(&state.db, (body.from_date, body.to_date), body.filed_on, &claims.sub).await?);
    let id = made["id"].as_str();
    AuditService::log(&state.db, Some(&claims.sub), "mark_filed", "vat_return", id, None, Some(&made.to_string())).await?;
    Ok(Json(made))
}

#[utoipa::path(delete, path = "/api/v1/vat-returns/{id}", responses((status = 200)), security(("bearer" = [])))]
pub async fn unmark_vat_return_filed(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    vat_filing::unmark(&state.db, &id).await?;
    AuditService::log(&state.db, Some(&claims.sub), "unmark_filed", "vat_return", Some(&id), None, None).await?;
    Ok(Json(json!({ "removed": true })))
}

#[utoipa::path(get, path = "/api/v1/dunning/old-fees", responses((status = 200)), security(("bearer" = [])))]
pub async fn old_reminder_fees(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!(reminder_fee_old::list(&state.db).await?)))
}

#[derive(serde::Deserialize, utoipa::ToSchema)]
pub struct DecideOldFeeRequest {
    /// paid (with the invoice, nothing is booked), open, or waive (booked back)
    #[schema(value_type = String)]
    pub decision: reminder_fee_old::Decision,
}

#[utoipa::path(post, path = "/api/v1/dunning/old-fees/{entry_id}", request_body = DecideOldFeeRequest, responses((status = 200)), security(("bearer" = [])))]
pub async fn decide_old_reminder_fee(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(entry_id): Path<String>,
    Json(body): Json<DecideOldFeeRequest>,
) -> Result<Json<Value>, AppError> {
    reminder_fee_old::decide(&state.db, &entry_id, body.decision, &claims.sub).await?;
    let made = json!({ "decision": format!("{:?}", body.decision).to_lowercase() });
    AuditService::log(&state.db, Some(&claims.sub), "decide_fee", "dunning_entry", Some(&entry_id), None, Some(&made.to_string())).await?;
    Ok(Json(made))
}
