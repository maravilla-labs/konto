use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use konto_common::enums::TokenType;
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::api_key_service::ApiKeyService;
use konto_core::services::auth_service::AuthService;

use crate::state::AppState;

/// Find out who calls, from a sign-in token or an API key, with the role they
/// have now.
pub async fn auth_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let auth_header = request
        .headers()
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Unauthorized("Missing authorization header".to_string()))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .ok_or_else(|| AppError::Unauthorized("Invalid authorization format".to_string()))?;

    if ApiKeyService::is_key(token) {
        let (claims, access) = ApiKeyService::authenticate(&state.db, token).await?;
        request.extensions_mut().insert(claims);
        request.extensions_mut().insert(access);
        return Ok(next.run(request).await);
    }

    let claims = state.jwt.verify_token(token)?;

    if claims.token_type != TokenType::Access {
        return Err(AppError::Unauthorized("Invalid token type".to_string()));
    }

    let claims = AuthService::current_claims(&state.db, claims).await?;
    request.extensions_mut().insert(claims);
    Ok(next.run(request).await)
}

/// Extract claims from request extensions.
pub fn get_claims(request: &Request) -> Result<&Claims, AppError> {
    request
        .extensions()
        .get::<Claims>()
        .ok_or_else(|| AppError::Unauthorized("Not authenticated".to_string()))
}
