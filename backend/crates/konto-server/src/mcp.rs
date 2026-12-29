//! Konto for assistants that reach it over the internet: the Model Context
//! Protocol at one address, one JSON answer per request, nothing kept between
//! them. The caller's own sign-in is passed on, so their role decides.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use konto_api::state::AppState;
use konto_assistant::api::Books;
use konto_assistant::file::{self, File};
use konto_assistant::protocol::{Backend, respond};
use konto_assistant::run::{failed, prepare};
use konto_assistant::{Desk, Later};
use serde_json::{Value, json};
use std::sync::OnceLock;

/// Tools use the interface of this very server.
static PORT: OnceLock<u16> = OnceLock::new();

pub fn listening(port: u16) {
    let _ = PORT.set(port);
}

struct Caller {
    token: String,
    user: String,
    /// Address of the screens.
    site: String,
}

impl Backend for Caller {
    const LOCAL: bool = false;

    async fn call(&self, tool: &str, mut arguments: Value) -> Value {
        let books = async {
            prepare(tool, &mut arguments)?;
            let file = file::given(&arguments)?;
            let books = Books {
                http: reqwest::Client::builder().no_proxy().build().map_err(|e| e.to_string())?,
                base: format!("http://127.0.0.1:{}/api/v1", PORT.get().ok_or("Konto is still starting")?),
                token: self.token.clone(),
                user: self.user.clone(),
                company: String::new(),
                place: format!("at {}", self.site),
                desk: Box::new(Elsewhere(self.site.clone())),
            };
            Ok::<_, String>((books.named().await?, file))
        };
        match books.await {
            Ok((books, file)) => books.call(tool, &arguments, file).await,
            Err(e) => failed(&e),
        }
    }
}

/// The person is somewhere else, so a page can only be named.
struct Elsewhere(String);

impl Desk for Elsewhere {
    fn show(&self, path: String) -> Result<Value, String> {
        Ok(json!({ "address": format!("{}{path}", self.0), "note": "Give the user this address to open the page." }))
    }

    fn choose<'a>(&'a self, _: &'a str, _: &'a [&'a str]) -> Later<'a, File> {
        Box::pin(async { Err("Nothing was attached or imported. Give content_base64 and file_name.".into()) })
    }
}

pub async fn answer(
    State(state): State<AppState>,
    axum::Extension(claims): axum::Extension<konto_core::auth::jwt::Claims>,
    headers: HeaderMap,
    Json(message): Json<Value>,
) -> Response {
    let token = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "));
    let site = state.config.cors_origin.split(',').next().unwrap_or_default().trim_end_matches('/');
    let caller = Caller { token: token.unwrap_or_default().into(), user: claims.email, site: site.into() };
    match respond(&message, &caller).await {
        Some(answer) => ([(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}
