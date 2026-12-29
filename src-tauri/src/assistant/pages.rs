//! Shows a page of the app because an assistant was asked to.

use base64::{Engine, engine::general_purpose::STANDARD};
use konto_assistant::file::{File, LARGEST};
use konto_assistant::{Desk, Later};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;

static APP: OnceLock<AppHandle> = OnceLock::new();
/// The screens may not be loaded yet, so the page waits until they take it.
static NEXT: Mutex<Option<String>> = Mutex::new(None);

/// Title of the window for choosing a file, in the user's language.
static CHOOSE: Mutex<String> = Mutex::new(String::new());

pub fn set_choose_text(text: String) {
    *CHOOSE.lock().unwrap_or_else(PoisonError::into_inner) = text;
}

/// Lets the user choose a file for `purpose`; nobody else can answer.
async fn choose_file(purpose: &str, endings: &[&str]) -> Result<PathBuf, String> {
    let app = APP.get().ok_or("Konto is still starting")?;
    crate::tray::show(app);
    let title = CHOOSE.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let (answer, chosen) = tokio::sync::oneshot::channel();
    let dialog = app.dialog().file().set_title(format!("{title}: {purpose}")).add_filter("", endings);
    dialog.pick_file(move |file| drop(answer.send(file)));
    // Before the assistant gives up, so a late choice does nothing unexpected.
    let chosen = tokio::time::timeout(Duration::from_secs(170), chosen).await;
    let path = chosen.ok().and_then(Result::ok).flatten().and_then(|file| file.into_path().ok());
    path.ok_or_else(|| "The user has not chosen a file. Nothing was attached or imported.".into())
}

pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/// The windows of this app.
pub struct Screens;

impl Desk for Screens {
    fn show(&self, path: String) -> Result<Value, String> {
        let app = APP.get().ok_or("Konto is still starting")?;
        *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(path.clone());
        crate::tray::show(app);
        app.emit("assistant-page", ()).map_err(|e| e.to_string())?;
        Ok(json!({ "shown": path }))
    }

    fn choose<'a>(&'a self, purpose: &'a str, endings: &'a [&'a str]) -> Later<'a, File> {
        Box::pin(async move {
            let path = choose_file(purpose, endings).await?;
            let about = |e: std::io::Error| format!("{} cannot be read: {e}", path.display());
            if std::fs::metadata(&path).map_err(about)?.len() > LARGEST as u64 {
                return Err(format!("{} is larger than 10 MB.", path.display()));
            }
            let data = STANDARD.encode(std::fs::read(&path).map_err(about)?);
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            Ok(File { from: path.to_string_lossy().into_owned(), name, data })
        })
    }
}

/// An assistant may have changed something, so the screens load it again.
pub fn changed() {
    if let Some(app) = APP.get() {
        let _ = app.emit("assistant-changed", ());
    }
}

#[tauri::command]
pub fn assistant_take_page() -> Option<String> {
    NEXT.lock().unwrap_or_else(PoisonError::into_inner).take()
}
