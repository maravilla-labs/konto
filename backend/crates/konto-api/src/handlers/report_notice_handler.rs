use axum::extract::{Path, Query, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::{open_reconciliation, report_notices, year_openings};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OpenItemsParams {
    /// `receivable` or `payable`.
    pub kind: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OpeningDecisionRequest {
    /// `true` counts the booking, `false` leaves it out, `null` lets Konto decide.
    pub counted: Option<bool>,
}

fn json<T: serde::Serialize>(value: T) -> Result<Json<serde_json::Value>, AppError> {
    serde_json::to_value(value).map(Json).map_err(|e| AppError::Internal(e.to_string()))
}

/// Year openings left out of the balances, and fiscal years that share days.
#[utoipa::path(
    get, path = "/api/v1/reports/notices",
    responses((status = 200, body = serde_json::Value)),
    security(("bearer" = [])),
    tag = "reports"
)]
pub async fn notices(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    json(report_notices::find(&state.db).await?)
}

/// Why the open receivables or payables differ from the ledger account.
#[utoipa::path(
    get, path = "/api/v1/reports/open-items",
    params(OpenItemsParams),
    responses((status = 200, body = serde_json::Value)),
    security(("bearer" = [])),
    tag = "reports"
)]
pub async fn open_items(
    State(state): State<AppState>,
    Query(params): Query<OpenItemsParams>,
) -> Result<Json<serde_json::Value>, AppError> {
    let receivable = match params.kind.as_str() {
        "receivable" => true,
        "payable" => false,
        _ => return Err(AppError::Validation("kind is receivable or payable".into())),
    };
    json(open_reconciliation::reconcile(&state.db, receivable).await?)
}

/// Whether a year-opening booking counts in the balances.
#[utoipa::path(
    put, path = "/api/v1/reports/opening-bookings/{entry_id}",
    request_body = OpeningDecisionRequest,
    responses((status = 200, body = serde_json::Value)),
    security(("bearer" = [])),
    tag = "reports"
)]
pub async fn decide_opening(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(entry_id): Path<String>,
    Json(body): Json<OpeningDecisionRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    year_openings::decide(&state.db, &entry_id, body.counted, &claims.sub).await?;
    let new = serde_json::json!({ "opening_counted": body.counted }).to_string();
    AuditService::log(&state.db, Some(&claims.sub), "update", "journal_entry", Some(&entry_id), None, Some(&new))
        .await?;
    json(report_notices::find(&state.db).await?)
}
