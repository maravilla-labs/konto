//! The only uploaded files served without a login: the company logo (shown on
//! the login page) and avatars, which the browser loads as plain images.
//! Receipts sit in the same folder and go through the API instead.

use axum::extract::{Path, Request};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use konto_api::state::AppState;
use tower::ServiceExt;
use tower_http::services::ServeFile;

pub fn public_uploads() -> Router<AppState> {
    Router::new()
        .route("/uploads/{file}", get(logo))
        .route("/uploads/avatars/{file}", get(avatar))
}

async fn logo(Path(file): Path<String>, request: Request) -> Response {
    if !file.starts_with("logo.") {
        return StatusCode::NOT_FOUND.into_response();
    }
    serve("uploads", &file, request).await
}

async fn avatar(Path(file): Path<String>, request: Request) -> Response {
    serve("uploads/avatars", &file, request).await
}

/// `file` is one decoded path segment, so it may contain `/` or `..`.
async fn serve(dir: &str, file: &str, request: Request) -> Response {
    if file.contains(['/', '\\', '\0']) || file.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    match ServeFile::new(format!("{dir}/{file}")).oneshot(request).await {
        Ok(response) => response.into_response(),
        Err(never) => match never {},
    }
}
