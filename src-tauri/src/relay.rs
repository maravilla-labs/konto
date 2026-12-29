//! Passes the requests of the app's own screens on to a hosted Konto. The
//! screens stay the same; only the address they use differs. It contains a
//! secret made anew every time, so no other program or user on this computer can
//! use the sign-in.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use konto_crypto::Dek;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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
    secret: String,
    stopped: Arc<AtomicBool>,
}

/// Ends when dropped.
pub struct Running {
    /// Where the screens send their requests, secret included.
    pub address: String,
    stopped: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Open connections outlive the task, so they are refused as well.
        self.stopped.store(true, Ordering::Relaxed);
        self.task.abort();
    }
}

/// Listens on this computer only.
pub async fn start(connection: Connection) -> Result<Running, String> {
    let secret = Dek::generate().map_err(|e| e.to_string())?.to_hex();
    let stopped = Arc::new(AtomicBool::new(false));
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let relay = Relay { connection, http, secret: secret.clone(), stopped: stopped.clone() };
    let app = axum::Router::new().fallback(handle).with_state(Arc::new(relay));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let task = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!("The connection to the hosted Konto ended: {e}");
        }
    });
    Ok(Running { address: format!("http://127.0.0.1:{port}/{secret}"), stopped, task })
}

/// Where a request for `path` goes, if it may go anywhere. Judged after the
/// address is parsed, because that resolves `..` in all its spellings.
fn target(relay: &Relay, path: &str) -> Option<reqwest::Url> {
    let path = path.strip_prefix('/')?.strip_prefix(relay.secret.as_str())?;
    if !path.starts_with('/') {
        return None;
    }
    let home = reqwest::Url::parse(&relay.connection.url).ok()?;
    let url = reqwest::Url::parse(&format!("{}{path}", relay.connection.url)).ok()?;
    let inside = url.path().starts_with("/api/") || url.path().starts_with("/uploads/");
    (inside && url.origin() == home.origin()).then_some(url)
}

async fn handle(State(relay): State<Arc<Relay>>, request: Request) -> Response {
    let origin = request.headers().get(header::ORIGIN).cloned();
    // Pictures are loaded without an origin; the secret protects those too.
    let ours = origin.as_ref().is_none_or(|o| ORIGINS.iter().any(|known| o.as_bytes() == known.as_bytes()));
    let local = request.headers().get(header::HOST).is_some_and(|h| h.as_bytes().starts_with(b"127.0.0.1:"));
    let path = request.uri().path_and_query().map_or("/", |p| p.as_str());
    let target = target(&relay, path).filter(|_| ours && local && !relay.stopped.load(Ordering::Relaxed));
    let Some(target) = target else { return StatusCode::FORBIDDEN.into_response() };
    let mut response = if request.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        forward(&relay, target, request).await.unwrap_or_else(|e| {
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

async fn forward(relay: &Relay, target: reqwest::Url, request: Request) -> Result<Response, reqwest::Error> {
    let (parts, body) = request.into_parts();
    let mut headers = parts.headers;
    clean(&mut headers);
    let answer = relay
        .http
        .request(parts.method, target)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_with_the_secret_and_only_to_data() {
        let connection = Connection {
            url: "https://acme.konto.test".into(),
            handle: "acme".into(),
            name: "Acme".into(),
            access: "x".into(),
        };
        let (http, stopped) = (reqwest::Client::new(), Arc::new(AtomicBool::new(false)));
        let relay = Relay { connection, http, secret: "s3cret".into(), stopped };
        let to = |path: &str| target(&relay, path).map(String::from);
        assert_eq!(to("/s3cret/api/v1/x?y=1").as_deref(), Some("https://acme.konto.test/api/v1/x?y=1"));
        assert!(to("/s3cret/uploads/logo.png").is_some());
        for path in [
            "/api/v1/x", "/wrong/api/v1/x", "/s3cretapi/v1/x", "/s3cret/cloud/books", "/s3cret@evil.test/api/",
            "/s3cret/api/../cloud/books", "/s3cret/api/%2e%2e/cloud/books", "/s3cret/api/..\\cloud/books",
        ] {
            assert_eq!(to(path), None, "{path}");
        }
    }
}
