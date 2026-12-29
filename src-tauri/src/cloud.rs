//! Connection to a hosted Konto. People sign in with their normal browser, which
//! hands a one-time code back through a `maravilla-konto:` link; only the app
//! that started the sign-in can use it (PKCE). The local books stay untouched.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use konto_crypto::{Dek, aead};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Emitter};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_opener::OpenerExt;

use crate::backup::{self, Failure};
use crate::{books, relay, server, session};

const PORTAL: &str = "https://konto.maravilla.cloud";
const FILE: &str = "cloud.json";

/// `None` while the app works with its own books.
static RELAY: Mutex<Option<relay::Running>> = Mutex::new(None);
static ATTEMPT: Mutex<Option<Attempt>> = Mutex::new(None);
static EVENT: Mutex<Option<Event>> = Mutex::new(None);

struct Attempt {
    state: String,
    verifier: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Connection {
    pub url: String,
    pub handle: String,
    pub name: String,
    pub access: String,
}

/// Stored in the app's folder. One person may work in several organisations.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    /// Handle of the hosted Konto on screen; `None` for the books on this
    /// computer.
    active: Option<String>,
    /// The [`Connection`]s under the data key.
    sealed: String,
    #[serde(skip)]
    list: Vec<Connection>,
}

/// What the screens have to react to.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    /// Signed in; the tokens go where the screens keep theirs. Nothing has
    /// switched yet: people first choose what happens to their own books.
    /// `empty`: nothing was entered in the hosted Konto so far.
    /// `admin`: may replace the books there.
    Connected {
        handle: String,
        name: String,
        access_token: String,
        refresh_token: String,
        empty: bool,
        admin: bool,
    },
    /// "Open in desktop app" was clicked on the web page of `org`.
    Open { org: String },
    Failed,
}

#[derive(Serialize)]
pub struct Known {
    handle: String,
    name: String,
    url: String,
}

#[derive(Serialize)]
pub struct Status {
    active: Option<String>,
    known: Vec<Known>,
    /// The books on this computer were copied to a hosted Konto.
    moved: bool,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(flatten)]
    connection: Connection,
    access_token: String,
    refresh_token: String,
    empty: bool,
    admin: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Another address only for tests; a link can never change it.
fn portal() -> String {
    std::env::var("KONTO_CLOUD_URL").unwrap_or_else(|_| PORTAL.to_string())
}

fn dek() -> Result<Dek, String> {
    session::unlocked_dek().ok_or_else(|| "the database is locked".to_string())
}

fn file() -> Result<PathBuf, String> {
    Ok(server::context()?.1.join(FILE))
}

fn load() -> Saved {
    let read = || {
        let mut saved: Saved = serde_json::from_slice(&std::fs::read(file().ok()?).ok()?).ok()?;
        let sealed = URL_SAFE_NO_PAD.decode(&saved.sealed).ok()?;
        saved.list = serde_json::from_slice(&aead::open(dek().ok()?.as_bytes(), &sealed).ok()?).ok()?;
        Some(saved)
    };
    read().unwrap_or_default()
}

fn save(mut saved: Saved) -> Result<(), String> {
    let plain = serde_json::to_vec(&saved.list).map_err(|e| e.to_string())?;
    let sealed = aead::seal(dek()?.as_bytes(), &plain).map_err(|e| e.to_string())?;
    saved.sealed = URL_SAFE_NO_PAD.encode(sealed);
    let text = serde_json::to_vec(&saved).map_err(|e| e.to_string())?;
    std::fs::write(file()?, text).map_err(|e| e.to_string())
}

impl Saved {
    fn find(&self, handle: &str) -> Option<Connection> {
        self.list.iter().find(|c| c.handle == handle).cloned()
    }
}

/// Handle of the hosted Konto on screen, even if it cannot be reached.
pub fn shown() -> Option<String> {
    load().active
}

/// Address the screens use while a hosted Konto is open.
pub fn relay_address() -> Option<String> {
    let address = || lock(&RELAY).as_ref().map(|running| running.address.clone());
    if address().is_none()
        && let saved = load()
        && let Some(connection) = saved.active.as_ref().and_then(|handle| saved.find(handle))
        && let Err(e) = start_relay(connection)
    {
        tracing::error!("Could not start the connection to the hosted Konto: {e}");
    }
    address()
}

/// Ends the one before.
fn start_relay(connection: Connection) -> Result<(), String> {
    let (rt, _) = server::context()?;
    let running = rt.block_on(relay::start(connection))?;
    *lock(&RELAY) = Some(running);
    Ok(())
}

/// Receives `maravilla-konto:` links, also the one that started the app.
pub fn listen(app: &AppHandle) {
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        urls.iter().for_each(|url| opened(app, url));
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        event.urls().iter().for_each(|url| opened(&handle, url));
    });
}

/// Any web page can open such a link, so nothing in it is trusted.
fn opened(app: &AppHandle, url: &url::Url) {
    let value = |name: &str| url.query_pairs().find(|(n, _)| n == name).map(|(_, v)| v.into_owned());
    match url.host_str() {
        Some("connected") => {
            let (Some(code), Some(state)) = (value("code"), value("state")) else { return };
            let attempt = lock(&ATTEMPT).take_if(|a| a.state == state);
            let Some(attempt) = attempt else { return };
            let app = app.clone();
            let Ok((rt, _)) = server::context() else { return };
            rt.spawn(async move {
                let event = finish(&attempt, &code).await.unwrap_or_else(|e| {
                    tracing::error!("Connecting to the hosted Konto failed: {e}");
                    Event::Failed
                });
                announce(&app, event);
            });
        }
        Some("open") => {
            if let Some(org) = value("org").filter(|o| valid_handle(o)) {
                announce(app, Event::Open { org });
            }
        }
        _ => {}
    }
}

/// The screens may not be loaded yet, so the event waits until they take it.
fn announce(app: &AppHandle, event: Event) {
    *lock(&EVENT) = Some(event);
    let _ = app.emit("cloud", ());
    crate::tray::show(app);
}

fn valid_handle(handle: &str) -> bool {
    (1..=63).contains(&handle.len())
        && handle.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn finish(attempt: &Attempt, code: &str) -> Result<Event, String> {
    let body = serde_json::json!({ "code": code, "verifier": attempt.verifier });
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let answer = http.post(format!("{}/desktop/token", portal())).json(&body).send().await;
    let answer = answer.and_then(|a| a.error_for_status()).map_err(|e| e.to_string())?;
    let answer: Answer = answer.json().await.map_err(|e| e.to_string())?;
    let (handle, name) = (answer.connection.handle.clone(), answer.connection.name.clone());
    let mut saved = load();
    saved.list.retain(|c| c.handle != handle);
    saved.list.push(answer.connection);
    saved.list.sort_by_key(|c| c.name.to_lowercase());
    save(saved)?;
    Ok(Event::Connected {
        handle,
        name,
        access_token: answer.access_token,
        refresh_token: answer.refresh_token,
        empty: answer.empty,
        admin: answer.admin,
    })
}

#[tauri::command]
pub fn cloud_status() -> Status {
    let saved = load();
    Status {
        active: relay_address().and(saved.active),
        known: saved.list.into_iter().map(|c| Known { handle: c.handle, name: c.name, url: c.url }).collect(),
        moved: file().is_ok_and(|f| f.parent().is_some_and(moved)),
    }
}

/// While set, the books on this computer create and send nothing by themselves:
/// the hosted copy does.
const MOVED: &str = "moved-to-cloud";

pub fn moved(app_data_dir: &Path) -> bool {
    app_data_dir.join(MOVED).exists()
}

/// Copy the books on this computer to the hosted Konto. `replace`: people agreed
/// to give up what is there. Returns the sign-in for the copied books.
#[tauri::command]
pub async fn cloud_copy_books(
    token: Option<String>,
    handle: String,
    cloud_token: String,
    replace: bool,
) -> Result<serde_json::Value, Failure> {
    backup::blocking(move || {
        let (rt, dir) = server::context().map_err(Failure::internal)?;
        rt.block_on(backup::authorize_admin(token.as_deref()))?;
        let connection = load().find(&handle).ok_or_else(|| Failure::internal("not connected"))?;
        let dek = dek().map_err(Failure::internal)?;
        // First, so nothing is sent from here that the copy does not know of.
        session::stop_schedulers();
        let sent = rt.block_on(books::send(dir, &dek, &connection, &cloud_token, replace));
        match &sent {
            Ok(_) => std::fs::write(dir.join(MOVED), "").map_err(Failure::internal)?,
            Err(_) if !moved(dir) => rt.block_on(async { resume() }),
            Err(_) => {}
        }
        sent
    })
    .await
}

fn resume() {
    if let session::State::Running(server) = session::state() {
        session::start_schedulers(&server.db);
    }
}

/// Work with the books on this computer again, reminders included.
#[tauri::command]
pub async fn cloud_resume_local(token: Option<String>) -> Result<(), Failure> {
    backup::blocking(move || {
        let (rt, dir) = server::context().map_err(Failure::internal)?;
        rt.block_on(backup::authorize_admin(token.as_deref()))?;
        std::fs::remove_file(dir.join(MOVED)).map_err(Failure::internal)?;
        rt.block_on(async { resume() });
        Ok(())
    })
    .await
}

/// Opens the sign-in in the normal browser.
#[tauri::command]
pub fn cloud_connect(app: AppHandle, org: Option<String>) -> Result<(), String> {
    dek()?;
    let random = || Dek::generate().map(|d| d.to_hex()).map_err(|e| e.to_string());
    let attempt = Attempt { state: random()?, verifier: random()? };
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(attempt.verifier.as_bytes()));
    let mut url = url::Url::parse(&format!("{}/desktop", portal())).map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("challenge", &challenge).append_pair("state", &attempt.state);
    if let Some(org) = org.filter(|o| valid_handle(o)) {
        url.query_pairs_mut().append_pair("org", &org);
    }
    *lock(&ATTEMPT) = Some(attempt);
    open_in_browser(&app, url.as_str())
}

/// macOS refuses when the browser it picks does not answer, for example a second
/// Chrome that a test tool left behind. Safari is always there.
fn open_in_browser(app: &AppHandle, url: &str) -> Result<(), String> {
    let first = app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string());
    let Err(error) = &first else { return first };
    tracing::error!("The browser could not be opened: {error}");
    #[cfg(target_os = "macos")]
    if std::process::Command::new("/usr/bin/open").args(["-b", "com.apple.Safari", url]).status().is_ok_and(|s| s.success()) {
        return Ok(());
    }
    first
}

#[tauri::command]
pub fn cloud_take_event() -> Option<Event> {
    lock(&EVENT).take()
}

/// Show the hosted Konto of `handle`, or the books on this computer.
#[tauri::command]
pub fn cloud_use(handle: Option<String>) -> Result<(), String> {
    let mut saved = load();
    let connection = match &handle {
        Some(handle) => Some(saved.find(handle).ok_or("not connected")?),
        None => None,
    };
    saved.active = handle;
    save(saved)?;
    match connection {
        Some(connection) => start_relay(connection),
        None => {
            *lock(&RELAY) = None;
            Ok(())
        }
    }
}

/// Forget a hosted Konto. Its data stays where it is.
#[tauri::command]
pub fn cloud_disconnect(handle: String) -> Result<(), String> {
    let mut saved = load();
    saved.list.retain(|c| c.handle != handle);
    if saved.active.as_ref() == Some(&handle) {
        saved.active = None;
        *lock(&RELAY) = None;
    }
    save(saved)?;
    crate::assistant::forget(&handle)
}
