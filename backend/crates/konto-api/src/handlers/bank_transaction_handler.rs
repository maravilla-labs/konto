use rust_decimal::Decimal;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::auth::rbac::Area;
use konto_core::services::audit_service::AuditService;
use konto_core::services::bank_reconciliation_service::{self, BankReconciliationService, MatchRequest, Part};
use konto_core::services::export_service::ExportService;
use konto_db::entities::bank_transaction;
use konto_db::repository::bank_transaction_repo::BankTransactionRepo;

use super::bank_answers::Answers;
use crate::dto::bank_transaction::*;
use crate::state::AppState;

/// Salaries may be changed through the bank by whoever may change them in payroll.
fn may_change_payroll(claims: &Claims) -> bool {
    Area::AdminManaged.allows(claims.role, false)
}

pub(super) async fn log(state: &AppState, claims: &Claims, action: &str, id: &str, what: &str) {
    let _ = AuditService::log(&state.db, Some(&claims.sub), action, "bank_transaction", Some(id), None, Some(what)).await;
}

/// List bank transactions (paginated, filterable).
#[utoipa::path(
    get, path = "/api/v1/bank-transactions",
    params(BankTransactionListParams),
    responses((status = 200, body = Vec<BankTransactionResponse>)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn list_bank_transactions(
    State(state): State<AppState>,
    Query(params): Query<BankTransactionListParams>,
) -> Result<impl IntoResponse, AppError> {
    let csv = params.format.as_deref() == Some("csv");
    let (page, per_page) =
        if csv { (1, konto_common::pagination::ALL_ROWS) } else { (params.page(), params.per_page()) };
    let (txs, total) = BankTransactionRepo::find_paginated(
        &state.db, page, per_page, params.bank_account_id.as_deref(), params.status.as_deref(),
    ).await.map_err(|e| AppError::Database(e.to_string()))?;
    let data = Answers::load(&state.db).await?.transactions(&state.db, txs).await?;
    if csv {
        let rows: Vec<BankTransactionRow> = data.into_iter().map(Into::into).collect();
        return Ok((
            [(header::CONTENT_TYPE, "text/csv".to_string()),
             (header::CONTENT_DISPOSITION, "attachment; filename=\"bank_transactions.csv\"".to_string())],
            ExportService::to_csv(&rows)?,
        ).into_response());
    }
    Ok(Json(serde_json::json!({ "data": data, "total": total })).into_response())
}

async fn answer(state: &AppState, tx: bank_transaction::Model) -> Result<BankTransactionResponse, AppError> {
    let mut all = Answers::load(&state.db).await?.transactions(&state.db, vec![tx]).await?;
    all.pop().ok_or_else(|| AppError::NotFound("Transaction not found".into()))
}

fn part(kind: &Option<String>, id: &Option<String>, settles: Option<Decimal>) -> Option<Part> {
    Some(Part { kind: kind.clone()?, target_id: id.clone()?, amount: None, settles })
}

fn request(item: &ManualMatchRequest, claims: &Claims) -> MatchRequest {
    let several = item.parts.iter().map(|p| Part {
        kind: p.target_type.clone(), target_id: p.target_id.clone(), amount: p.amount, settles: p.settles,
    });
    MatchRequest {
        parts: part(&item.target_type, &item.target_id, item.settles).into_iter().chain(several).collect(),
        difference_account_id: item.difference_account_id.clone(),
        may_change_payroll: may_change_payroll(claims),
    }
}

async fn match_one(
    state: &AppState,
    claims: &Claims,
    id: &str,
    item: &ManualMatchRequest,
) -> Result<bank_transaction::Model, AppError> {
    let request = request(item, claims);
    let tx = BankReconciliationService::match_transaction(&state.db, id, &request, &claims.sub).await?;
    let parts: Vec<_> = request.parts.iter().map(|p| format!("{} {}", p.kind, p.target_id)).collect();
    log(state, claims, "manual_match", id, &format!("Matched to {}", parts.join(", "))).await;
    Ok(tx)
}

/// Match a transaction with what it pays and book the payment: an invoice (in part
/// if less arrived), an expense, a salary, a payroll run, an account, or an
/// entry that is in the journal already.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/{id}/match",
    request_body = ManualMatchRequest,
    responses((status = 200, body = BankTransactionResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn manual_match(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<ManualMatchRequest>,
) -> Result<Json<BankTransactionResponse>, AppError> {
    let tx = match_one(&state, &claims, &id, &body).await?;
    Ok(Json(answer(&state, tx).await?))
}

/// Match many transactions. Each one is done completely or not at all.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/reconcile",
    request_body = ReconcileRequest,
    responses((status = 200, body = ReconcileResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn reconcile(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<ReconcileRequest>,
) -> Result<Json<ReconcileResponse>, AppError> {
    let mut results = Vec::new();
    for item in body.items {
        let id = item.transaction_id;
        let done = if item.target_type.as_deref() == Some("ignore") {
            ignore(&state, &claims, &id).await
        } else {
            let request = ManualMatchRequest {
                settles: None,
                target_type: item.target_type,
                target_id: item.target_id,
                parts: item.parts,
                difference_account_id: item.difference_account_id,
            };
            match_one(&state, &claims, &id, &request).await
        };
        let reason = match done {
            Ok(_) => None,
            Err(AppError::Database(e) | AppError::Internal(e)) => {
                tracing::error!("Bank transaction {id}: {e}");
                Some("An internal error occurred".into())
            }
            Err(e) => Some(e.to_string().trim_start_matches("Validation error: ").to_string()),
        };
        results.push(ReconcileResult { transaction_id: id, done: reason.is_none(), reason });
    }
    let done_count = results.iter().filter(|r| r.done).count() as u64;
    Ok(Json(ReconcileResponse { done_count, failed_count: results.len() as u64 - done_count, results }))
}

/// Book a transaction to an account. One of the two is the account of the bank.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/{id}/journal",
    request_body = CreateJournalFromTxRequest,
    responses((status = 200, body = BankTransactionResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn create_journal_from_tx(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<CreateJournalFromTxRequest>,
) -> Result<Json<BankTransactionResponse>, AppError> {
    let account = bank_reconciliation_service::other_account(
        &state.db, &id, &body.debit_account_id, &body.credit_account_id,
    ).await?;
    let request = ManualMatchRequest {
        settles: None,
        target_type: Some("account".into()), target_id: Some(account), ..ManualMatchRequest::default()
    };
    let tx = match_one(&state, &claims, &id, &request).await?;
    Ok(Json(answer(&state, tx).await?))
}

async fn ignore(state: &AppState, claims: &Claims, id: &str) -> Result<bank_transaction::Model, AppError> {
    let tx = BankReconciliationService::ignore(&state.db, id).await?;
    log(state, claims, "ignore", id, "Ignored").await;
    Ok(tx)
}

/// Ignore a transaction (mark as ignored).
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/{id}/ignore",
    responses((status = 200, body = BankTransactionResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn ignore_transaction(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<BankTransactionResponse>, AppError> {
    let tx = ignore(&state, &claims, &id).await?;
    Ok(Json(answer(&state, tx).await?))
}

/// Undo a match, a booking or an ignored transaction. Its journal entries are
/// reversed, and what it had paid is open again.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/{id}/undo",
    responses((status = 200, body = UndoResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn undo_match(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<UndoResponse>, AppError> {
    let undone =
        bank_reconciliation_service::undo(&state.db, &id, &claims.sub, may_change_payroll(&claims)).await?;
    let what = format!("Reversed journal entries: {}", undone.reversed_entries.join(", "));
    log(&state, &claims, "undo_match", &id, &what).await;
    Ok(Json(UndoResponse {
        transaction: answer(&state, undone.transaction).await?,
        reversed_journal_entry_ids: undone.reversed_entries,
    }))
}
