use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::services::read_only;
use konto_db::connection;
use konto_core::auth::jwt::Claims;
use konto_core::services::api_key_service::{ApiKeyService, NewKey};
use konto_core::services::audit_service::AuditService;
use konto_core::services::user_service::UserService;
use konto_db::entities::{api_key, user};

use crate::dto::api_key::{ApiKeyResponse, CreateApiKeyRequest, CreatedApiKeyResponse};
use crate::state::AppState;

fn response(key: api_key::Model, owner: Option<user::Model>) -> ApiKeyResponse {
    let expired = ApiKeyService::is_expired(key.expires_on);
    ApiKeyResponse::from_model(key, owner, expired)
}

/// Your API keys; administrators see those of everybody. Not available with an API key.
#[utoipa::path(
    get, path = "/api/v1/api-keys",
    responses((status = 200, body = Vec<ApiKeyResponse>)),
    security(("bearer" = [])),
    tag = "api-keys"
)]
pub async fn list_api_keys(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Vec<ApiKeyResponse>>, AppError> {
    let keys = ApiKeyService::list(&state.db, &claims).await?;
    Ok(Json(keys.into_iter().map(|(key, owner)| response(key, owner)).collect()))
}

/// Create an API key for yourself. The answer contains the key, once. Not available with an API key.
#[utoipa::path(
    post, path = "/api/v1/api-keys",
    request_body = CreateApiKeyRequest,
    responses((status = 201, body = CreatedApiKeyResponse), (status = 400, description = "No name, or a day in the past")),
    security(("bearer" = [])),
    tag = "api-keys"
)]
pub async fn create_api_key(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CreateApiKeyRequest>,
) -> Result<impl IntoResponse, AppError> {
    let new = NewKey { name: body.name, read_only: body.read_only, expires_on: body.expires_on };
    let (model, key) = ApiKeyService::create(&state.db, &claims.sub, new).await?;
    let (owner, _) = UserService::get_by_id(&state.db, &claims.sub).await?;
    let details = response(model, Some(owner));
    let values = serde_json::to_string(&details).ok();
    AuditService::log(
        &state.db, Some(&claims.sub), "create", "api_key",
        Some(&details.id), None, values.as_deref(),
    )
    .await?;
    let answer = Json(CreatedApiKeyResponse { details, key });
    Ok((StatusCode::CREATED, [(header::CACHE_CONTROL, "no-store")], answer))
}

/// Revoke an API key; it stops at once. Not available with an API key.
#[utoipa::path(
    delete, path = "/api/v1/api-keys/{id}",
    responses((status = 204), (status = 404, description = "Not one of your keys")),
    security(("bearer" = [])),
    tag = "api-keys"
)]
pub async fn revoke_api_key(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    // The one change a read-only Konto still makes: a leaked key must go.
    let db = if read_only::is_on() { connection::writable(&state.db).await.map_err(|e| AppError::Database(e.to_string()))? } else { state.db.clone() };
    let key = ApiKeyService::revoke(&db, &claims, &id).await?;
    let values = serde_json::to_string(&response(key, None)).ok();
    AuditService::log(
        &db, Some(&claims.sub), "revoke", "api_key",
        Some(&id), values.as_deref(), None,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
