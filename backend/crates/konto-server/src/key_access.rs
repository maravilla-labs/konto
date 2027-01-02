//! What requests with an API key may do, on top of the rules in `access.rs` for
//! the role of the key's owner.

use axum::http::Method;
use konto_common::error::AppError;
use konto_core::services::api_key_service::KeyAccess;

use crate::access::is_read;

/// Out of reach for API keys, whoever owns them and also for reading: people,
/// passwords, sign-ins and the keys themselves, so a leaked key cannot make itself
/// permanent. Also what only a person may confirm.
pub const NOT_FOR_KEYS: &[&str] = &[
    "/api/v1/api-keys",
    "/api/v1/api-keys/{id}",
    "/api/v1/employees/{id}/access",
    // A person compares an IBAN that came with a received invoice.
    "/api/v1/expenses/{id}/confirm-iban",
    "/api/v1/users",
    "/api/v1/users/{id}",
    "/api/v1/users/{id}/invitation",
    "/api/v1/users/{id}/password",
];

/// Every tool of an assistant calls the API with the same key and is checked there.
pub const ASSISTANTS: &str = "/api/v1/mcp";

/// What a key may do on top of the rules for its owner's role.
pub(crate) fn key_allows(key: KeyAccess, method: &Method, path: &str) -> Result<(), AppError> {
    if NOT_FOR_KEYS.contains(&path) {
        return Err(AppError::Forbidden("Not available with an API key".to_string()));
    }
    let asks_assistant = *method == Method::POST && path == ASSISTANTS;
    if key.read_only && !asks_assistant && !is_read(method, path) {
        return Err(AppError::Forbidden("This API key may only read".to_string()));
    }
    Ok(())
}
