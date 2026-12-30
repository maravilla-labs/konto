//! Konto for assistants that reach it over the internet: the Model Context
//! Protocol at one address, one JSON answer per request, nothing kept between
//! them. The caller's own sign-in is passed on, so their role decides.

use axum::{Extension, Json, Router};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use konto_api::state::AppState;
use konto_assistant::api::Books;
use konto_assistant::file::{self, File};
use konto_assistant::protocol::{Backend, respond};
use konto_assistant::run::{failed, prepare};
use konto_assistant::tools::{HANDED_OVER, takes_file};
use konto_assistant::{Desk, Later};
use serde_json::{Value, json};

/// Where this very server listens; tools use its interface.
#[derive(Clone, Copy)]
pub struct Port(u16);

/// Tells the assistants' address which port its own server has.
pub fn listening(app: Router, port: u16) -> Router {
    app.layer(Extension(Port(port)))
}

struct Caller {
    port: Option<u16>,
    token: String,
    user: String,
    /// Address of the screens.
    site: String,
}

impl Backend for Caller {
    const LOCAL: bool = false;

    async fn call(&self, tool: &str, mut arguments: Value) -> Value {
        let books = async {
            let handed_over = if takes_file(tool) {
                arguments.as_object_mut().and_then(|all| all.remove(HANDED_OVER)).filter(|file| !file.is_null())
            } else {
                None
            };
            prepare(tool, &mut arguments)?;
            let file = match handed_over {
                Some(file) => Some(crate::handed_over::fetch(&file).await?),
                None => file::given(&arguments)?,
            };
            let books = Books {
                http: reqwest::Client::builder().no_proxy().build().map_err(|e| e.to_string())?,
                base: format!("http://127.0.0.1:{}/api/v1", self.port.ok_or("Konto is still starting")?),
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
        Box::pin(async { Err("Nothing was attached or imported. Hand the file over as the description of this tool says.".into()) })
    }
}

pub async fn answer(
    State(state): State<AppState>,
    Extension(claims): Extension<konto_core::auth::jwt::Claims>,
    port: Option<Extension<Port>>,
    headers: HeaderMap,
    Json(message): Json<Value>,
) -> Response {
    let token = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "));
    let site = state.config.cors_origin.split(',').next().unwrap_or_default().trim_end_matches('/');
    let port = port.map(|Extension(Port(port))| port);
    let caller = Caller { port, token: token.unwrap_or_default().into(), user: claims.email, site: site.into() };
    match respond(&message, &caller).await {
        Some(answer) => ([(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}
