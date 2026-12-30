use axum::extract::{Extension, Path, State};
use axum::Json;
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::expense_correction::{self, Preview};
use konto_core::services::expense_difference;
use konto_db::repository::user_repo::UserRepo;

use crate::dto::expense::ExpenseResponse;
use crate::dto::expense_correction::*;
use crate::state::AppState;

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/correction/preview",
    request_body = CorrectExpenseRequest,
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn preview_correction(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<CorrectExpenseRequest>,
) -> Result<Json<Preview>, AppError> {
    Ok(Json(expense_correction::preview(&state.db, &id, &body.change()?).await?))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/correction",
    request_body = CorrectExpenseRequest,
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn correct_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<CorrectExpenseRequest>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let (saved, old, new) = expense_correction::apply(&state.db, &id, &body.change()?, &claims.sub).await?;
    AuditService::log(
        &state.db, Some(&claims.sub), "correct", "expense", Some(&id),
        serde_json::to_string(&old).ok().as_deref(), serde_json::to_string(&new).ok().as_deref(),
    ).await?;
    Ok(Json(ExpenseResponse::from(saved)))
}

#[utoipa::path(
    get, path = "/api/v1/expenses/{id}/corrections",
    responses((status = 200, body = CorrectionHistory)),
    security(("bearer" = []))
)]
pub async fn correction_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CorrectionHistory>, AppError> {
    let rows = expense_difference::history(&state.db, &id).await?;
    let mut entries = Vec::new();
    for row in rows {
        let user = match &row.user_id {
            Some(user) => UserRepo::find_by_id(&state.db, user).await.map_err(|e| AppError::Database(e.to_string()))?,
            None => None,
        };
        let total = |json: &Option<String>| {
            json.as_deref()
                .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
                .and_then(|v| v["total"].as_str().map(str::to_string))
        };
        entries.push(CorrectionHistoryEntry {
            old_total: total(&row.old_values),
            new_total: total(&row.new_values),
            kind: row.kind,
            at: row.created_at.to_string(),
            user_name: user.map(|u| u.full_name),
        });
    }
    let (open_difference, _) = expense_difference::open(&state.db, &id).await?;
    Ok(Json(CorrectionHistory { open_difference, entries }))
}

#[utoipa::path(
    get, path = "/api/v1/expenses/vat-check",
    responses((status = 200, body = Vec<ExpenseResponse>)),
    security(("bearer" = []))
)]
pub async fn expenses_to_check(State(state): State<AppState>) -> Result<Json<Vec<ExpenseResponse>>, AppError> {
    let found = expense_correction::to_check(&state.db).await?;
    Ok(Json(found.into_iter().map(ExpenseResponse::from).collect()))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/vat-checked",
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn mark_vat_checked(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    expense_correction::mark_checked(&state.db, &id, &claims.sub).await?;
    Ok(Json(serde_json::json!({ "checked": true })))
}
