use axum::extract::{Multipart, Path, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::bank_import_service::BankImportService;

use crate::dto::bank_transaction::{ImportResponse, ImportedStatementResponse};
use crate::state::AppState;

async fn uploaded(mut multipart: Multipart) -> Result<Vec<u8>, AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart error: {e}")))?
    {
        if field.name() == Some("file") {
            let data = field.bytes().await;
            return Ok(data.map_err(|e| AppError::BadRequest(format!("Failed to read file: {e}")))?.to_vec());
        }
    }
    Err(AppError::BadRequest("No file uploaded".into()))
}

async fn import(
    state: &AppState,
    claims: &Claims,
    bank_account_id: Option<&str>,
    multipart: Multipart,
) -> Result<Json<ImportResponse>, AppError> {
    let data = uploaded(multipart).await?;
    let done = BankImportService::import_file(&state.db, bank_account_id, &data).await?;
    for statement in &done {
        let _ = AuditService::log(
            &state.db,
            Some(&claims.sub),
            "import",
            "bank_transaction",
            Some(&statement.bank_account_id),
            None,
            Some(&format!(
                "Imported {} transactions from CAMT.053, skipped {} already present",
                statement.outcome.imported, statement.outcome.skipped
            )),
        )
        .await;
    }
    Ok(Json(ImportResponse {
        imported_count: done.iter().map(|s| s.outcome.imported).sum(),
        skipped_count: done.iter().map(|s| s.outcome.skipped).sum(),
        batch_id: done.first().map(|s| s.batch_id.clone()).unwrap_or_default(),
        statements: done
            .into_iter()
            .map(|s| ImportedStatementResponse {
                bank_account_id: s.bank_account_id,
                bank_account_name: s.bank_account_name,
                from_date: s.from.map(|d| d.to_string()),
                to_date: s.to.map(|d| d.to_string()),
                opening_balance: s.opening_balance,
                closing_balance: s.closing_balance,
                imported_count: s.outcome.imported,
                skipped_count: s.outcome.skipped,
            })
            .collect(),
    }))
}

/// Import a bank statement (camt.053, or a zip file with several) into the bank
/// account with the IBAN in the file. Books nothing.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/import",
    responses((status = 200, body = ImportResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn import_statement(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    multipart: Multipart,
) -> Result<Json<ImportResponse>, AppError> {
    import(&state, &claims, None, multipart).await
}

/// Import a bank statement (camt.053, or a zip file with several) into one bank
/// account. Books nothing.
#[utoipa::path(
    post, path = "/api/v1/bank-transactions/import/{bank_account_id}",
    responses((status = 200, body = ImportResponse)),
    security(("bearer" = [])),
    tag = "bank-transactions"
)]
pub async fn import_camt053(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bank_account_id): Path<String>,
    multipart: Multipart,
) -> Result<Json<ImportResponse>, AppError> {
    import(&state, &claims, Some(&bank_account_id), multipart).await
}
