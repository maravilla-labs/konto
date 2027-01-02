//! Every change an assistant makes is in the audit log as such.

use std::cell::Cell;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use konto_api::middleware::auth::get_claims;
use konto_api::state::AppState;
use konto_core::services::audit_service::{AuditService, BY_ASSISTANT};

pub async fn log_assistant_changes(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path().trim_start_matches("/api/v1/").to_string();
    let reads = request.method() == Method::GET || path.ends_with("/preview");
    if reads || !request.headers().contains_key("x-konto-assistant") {
        return next.run(request).await;
    }
    let user = get_claims(&request).ok().map(|claims| claims.sub.clone());
    let method = request.method().to_string();
    BY_ASSISTANT
        .scope(Cell::new(false), async move {
            let response = next.run(request).await;
            // Handlers that log say more; the rest gets at least this line.
            if response.status().is_success() && !BY_ASSISTANT.with(Cell::get) {
                let mut parts = path.split('/');
                let (kind, id) = (parts.next().unwrap_or_default(), parts.next());
                let call = serde_json::json!({ "call": format!("{method} {path}") }).to_string();
                if let Err(e) = AuditService::log(&state.db, user.as_deref(), "change", kind, id, None, Some(&call)).await {
                    tracing::error!("Audit log: {e}");
                }
            }
            response
        })
        .await
}
