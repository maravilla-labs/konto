//! While a hosted Konto is on screen, assistants work with its books. They use
//! the sign-in of the screens, kept in memory only: it ends when the person
//! signs out, and nobody has to connect an assistant again after signing in.

use konto_assistant::api::SILENT;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use super::store::Person;
use crate::cloud;

const SIGN_IN: &str = "The sign-in to Maravilla Cloud has expired, so nothing was read or changed. \
Ask the user to sign in in the Konto app, then try again.";
/// Access tokens last 15 minutes.
const FRESH: Duration = Duration::from_secs(10 * 60);

struct SignIn {
    handle: String,
    refresh: String,
    /// Access token, whose it is, and when it was issued.
    current: Option<(String, Person, Instant)>,
}

static SCREENS: Mutex<Option<SignIn>> = Mutex::const_new(None);

/// The hosted books on screen, as the person who is signed in there.
pub struct Hosted {
    pub handle: String,
    pub base: String,
    pub token: String,
    pub person: Person,
}

/// The screens report their sign-in whenever it changes; `None`: signed out.
#[tauri::command]
pub async fn assistant_sign_in(refresh_token: Option<String>) {
    let handle = cloud::shown();
    let next = handle.zip(refresh_token);
    *SCREENS.lock().await = next.map(|(handle, refresh)| SignIn { handle, refresh, current: None });
}

pub async fn on_screen(http: &reqwest::Client) -> Result<Hosted, String> {
    // Held while renewing, so signing out or switching cannot be undone by it.
    let mut screens = SCREENS.lock().await;
    let handle = cloud::shown().ok_or("Konto no longer shows these books. Try again.")?;
    let address = cloud::relay_address().ok_or(SILENT)?;
    let base = format!("{address}/api/v1");
    let sign_in = screens.as_mut().filter(|s| s.handle == handle).ok_or(SIGN_IN)?;
    let (token, person) = sign_in.token(http, &base).await?;
    Ok(Hosted { handle, base, token, person })
}

impl SignIn {
    /// Renewed first if it is about to end.
    async fn token(&mut self, http: &reqwest::Client, base: &str) -> Result<(String, Person), String> {
        if let Some((token, person, _)) = self.current.as_ref().filter(|(_, _, since)| since.elapsed() < FRESH) {
            return Ok((token.clone(), person.clone()));
        }
        let body = json!({ "refresh_token": self.refresh });
        let pair = answer(http.post(format!("{base}/auth/refresh")).json(&body)).await?;
        let word = |value: &Value| value.as_str().map(str::to_string).ok_or(SIGN_IN);
        let token = word(&pair["access_token"])?;
        let me = answer(http.get(format!("{base}/auth/me")).bearer_auth(&token)).await?;
        let person = Person { id: word(&me["id"])?, name: word(&me["full_name"])? };
        self.refresh = word(&pair["refresh_token"])?;
        self.current = Some((token.clone(), person.clone(), Instant::now()));
        Ok((token, person))
    }
}

async fn answer(request: reqwest::RequestBuilder) -> Result<Value, String> {
    let answer = request.send().await.map_err(|_| SILENT)?;
    match answer.status().as_u16() {
        200..300 => answer.json().await.map_err(|_| SILENT.into()),
        400..500 => Err(SIGN_IN.into()),
        _ => Err(SILENT.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use axum::{Json, Router};

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        address
    }

    fn signed_in(refresh: &str) -> SignIn {
        SignIn { handle: "acme".into(), refresh: refresh.into(), current: None }
    }

    #[tokio::test]
    async fn renews_the_sign_in_and_says_when_it_has_ended() {
        let app = Router::new()
            .route("/auth/refresh", post(|Json(asked): Json<Value>| async move {
                match asked["refresh_token"].as_str() {
                    Some("r1") => Ok(Json(json!({ "access_token": "a", "refresh_token": "r2" }))),
                    Some("down") => Err(StatusCode::BAD_GATEWAY),
                    _ => Err(StatusCode::UNAUTHORIZED),
                }
            }))
            .route("/auth/me", get(|| async { Json(json!({ "id": "u1", "full_name": "Ada" })) }));
        let (http, base) = (reqwest::Client::builder().no_proxy().build().unwrap(), serve(app).await);

        let mut screens = signed_in("r1");
        let person = Person { id: "u1".into(), name: "Ada".into() };
        assert_eq!(screens.token(&http, &base).await.unwrap(), ("a".to_string(), person));
        assert_eq!(screens.refresh, "r2");
        // Still fresh: "r2" would be refused above.
        assert!(screens.token(&http, &base).await.is_ok());

        assert_eq!(signed_in("ended").token(&http, &base).await.unwrap_err(), SIGN_IN);
        assert_eq!(signed_in("down").token(&http, &base).await.unwrap_err(), SILENT);
    }
}
