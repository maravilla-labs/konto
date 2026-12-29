//! The only uploaded files served without a login: the company logo (shown on
//! the login page) and avatars, which the browser loads as plain images.
//! Receipts sit in the same folder and go through the API instead.

use axum::extract::Path as UrlPath;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use konto_api::state::AppState;
use konto_core::services::public_files;
use std::path::Path;

pub fn public_uploads() -> Router<AppState> {
    Router::new()
        .route("/uploads/{file}", get(logo))
        .route("/uploads/avatars/{file}", get(avatar))
}

async fn logo(UrlPath(file): UrlPath<String>) -> Response {
    if !file.starts_with("logo.") {
        return StatusCode::NOT_FOUND.into_response();
    }
    serve("", &file)
}

async fn avatar(UrlPath(file): UrlPath<String>) -> Response {
    serve("avatars", &file)
}

/// `file` is one decoded path segment, so it may contain `/` or `..`.
fn serve(dir: &str, file: &str) -> Response {
    if file.contains(['/', '\\', ':', '\0']) || file.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let kind = match file.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        // Older versions accepted any type as a logo; a page must not run here.
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match public_files::read(&Path::new(public_files::DIR).join(dir).join(file)) {
        Ok(data) => ([(CONTENT_TYPE, kind), (CACHE_CONTROL, "no-cache")], data).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
