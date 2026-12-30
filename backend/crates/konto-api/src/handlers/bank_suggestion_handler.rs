//! How far the bank accounts are reconciled, and what open transactions could be.
use axum::extract::{Path, Query, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::bank_reconciliation_service::BankReconciliationService;
use konto_core::services::bank_suggestions::Suggestion;
use konto_db::entities::bank_transaction;

use super::bank_answers::Answers;
use super::bank_transaction_handler::log;
use crate::dto::bank_transaction::*;
use crate::state::AppState;

/// Transactions with suggestions in one answer.
const MOST_OPEN: usize = 50;

/// How far each bank account is reconciled: transactions still open, and the
/// balance of the bank next to the balance in the ledger.
#[utoipa::path(
    get, path = "/api/v1/bank-transactions/status",
    responses((status = 200, body = Vec<BankStatusResponse>)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn bank_status(State(state): State<AppState>) -> Result<Json<Vec<BankStatusResponse>>, AppError> {
    let answers = Answers::load(&state.db).await?;
    let all = BankReconciliationService::status(&state.db).await?;
    Ok(Json(all.into_iter().map(|s| answers.status(s)).collect()))
}

/// What a transaction probably belongs to, the most likely first.
#[utoipa::path(
    get, path = "/api/v1/bank-transactions/{id}/suggestions",
    responses((status = 200, body = Vec<SuggestionResponse>)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn suggestions(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<SuggestionResponse>>, AppError> {
    let answers = Answers::load(&state.db).await?;
    let found = BankReconciliationService::suggestions(&state.db, &id).await?;
    Ok(Json(found.into_iter().map(|s| answers.suggestion(s)).collect()))
}

/// Everything a transaction can pay: open invoices, approved expenses and
/// salaries, with what is still open.
#[utoipa::path(
    get, path = "/api/v1/bank-transactions/open-items",
    responses((status = 200, body = Vec<SuggestionResponse>)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn open_items(State(state): State<AppState>) -> Result<Json<Vec<SuggestionResponse>>, AppError> {
    let answers = Answers::load(&state.db).await?;
    let all = BankReconciliationService::open_items(&state.db).await?;
    Ok(Json(all.into_iter().map(|s| answers.suggestion(s)).collect()))
}

/// The unmatched transactions of a bank account, each with what it could be.
/// Changes nothing.
#[utoipa::path(
    get, path = "/api/v1/bank-transactions/suggestions",
    params(SuggestionParams),
    responses((status = 200, body = OpenSuggestionsResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn open_suggestions(
    State(state): State<AppState>,
    Query(params): Query<SuggestionParams>,
) -> Result<Json<OpenSuggestionsResponse>, AppError> {
    let all = BankReconciliationService::open_suggestions(&state.db, &params.bank_account_id).await?;
    let total = all.len() as u64;
    let start = params.page.unwrap_or(1).max(1).saturating_sub(1).saturating_mul(MOST_OPEN);
    let answers = Answers::load(&state.db).await?;
    let data = with_suggestions(&state, &answers, all.into_iter().skip(start).take(MOST_OPEN)).await?;
    Ok(Json(OpenSuggestionsResponse { data, total }))
}

/// Match what is certain by its reference, number or payer, and say for the rest
/// what it could be. The same amount alone never matches.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/auto-match/{bank_account_id}",
    responses((status = 200, body = AutoMatchResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn auto_match(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bank_account_id): Path<String>,
) -> Result<Json<AutoMatchResponse>, AppError> {
    let done = BankReconciliationService::auto_match(&state.db, &bank_account_id, &claims.sub).await?;
    for (tx, with) in &done.matched {
        log(&state, &claims, "auto_match", &tx.id, &format!("Matched to {} {}", with.target_type, with.target_id)).await;
    }
    let answers = Answers::load(&state.db).await?;
    let (matched_count, unmatched_count) = (done.matched.len() as u64, done.open.len() as u64);
    let matched = done.matched.into_iter().map(|(tx, with)| (tx, vec![with]));
    let open = done.open.into_iter().take(MOST_OPEN);
    Ok(Json(AutoMatchResponse {
        matched_count,
        unmatched_count,
        matched: with_suggestions(&state, &answers, matched).await?,
        open: with_suggestions(&state, &answers, open).await?,
    }))
}

async fn with_suggestions(
    state: &AppState,
    answers: &Answers,
    all: impl Iterator<Item = (bank_transaction::Model, Vec<Suggestion>)>,
) -> Result<Vec<TransactionSuggestions>, AppError> {
    let (transactions, found): (Vec<_>, Vec<_>) = all.unzip();
    let transactions = answers.transactions(&state.db, transactions).await?;
    Ok(transactions.into_iter().zip(found).map(|(transaction, found)| TransactionSuggestions {
        transaction,
        suggestions: found.into_iter().map(|s| answers.suggestion(s)).collect(),
    }).collect())
}
