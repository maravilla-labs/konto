//! Passes the requests of the app's own screens on to a hosted Konto. The
//! screens stay the same; only the port they use differs.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::sync::Arc;

use crate::cloud::Connection;

const ORIGINS: [&str; 4] =
    ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost", "http://localhost:5173"];
/// Belong to one connection or are set anew on the other side.
const DROPPED: [&str; 11] = [
    "connection", "keep-alive", "te", "trailer", "transfer-encoding", "upgrade", "host", "cookie",
    "set-cookie", "origin", "referer",
];

struct Relay {
    connection: Connection,
    http: reqwest::Client,
}

/// Listens on this computer only; returns the port.
pub async fn start(connection: Connection) -> Result<u16, String> {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let app = axum::Router::new().fallback(handle).with_state(Arc::new(Relay { connection, http }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!("The connection to the hosted Konto ended: {e}");
        }
    });
    Ok(port)
}

async fn handle(State(relay): State<Arc<Relay>>, request: Request) -> Response {
    let origin = request.headers().get(header::ORIGIN).cloned();
    // Pictures are loaded without an origin; every other page is turned away.
    let ours = origin.as_ref().is_none_or(|o| ORIGINS.iter().any(|known| o.as_bytes() == known.as_bytes()));
    let local = request.headers().get(header::HOST).is_some_and(|h| h.as_bytes().starts_with(b"127.0.0.1:"));
    let path = request.uri().path();
    if !ours || !local || !(path.starts_with("/api/") || path.starts_with("/uploads/")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = if request.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        forward(&relay, request).await.unwrap_or_else(|e| {
            tracing::warn!("Hosted Konto: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        })
    };
    if let Some(origin) = origin {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        let all = "GET, POST, PUT, PATCH, DELETE";
        headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static(all));
        let named = "authorization, content-type, accept, accept-language";
        headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static(named));
        headers.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, HeaderValue::from_static("content-disposition"));
    }
    response
}

async fn forward(relay: &Relay, request: Request) -> Result<Response, reqwest::Error> {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let mut headers = parts.headers;
    clean(&mut headers);
    let answer = relay
        .http
        .request(parts.method, format!("{}{path}", relay.connection.url))
        .headers(headers)
        .header(header::COOKIE, format!("konto_access={}", relay.connection.access))
        .body(reqwest::Body::wrap_stream(body.into_data_stream()))
        .send()
        .await?;
    let (status, mut headers) = (answer.status(), answer.headers().clone());
    clean(&mut headers);
    let mut response = Response::new(Body::from_stream(answer.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

fn clean(headers: &mut HeaderMap) {
    for name in DROPPED {
        headers.remove(name);
    }
}
