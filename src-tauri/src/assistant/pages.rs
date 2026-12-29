//! Shows a page of the app because an assistant was asked to.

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
pub async fn choose_file(purpose: &str, endings: &[&str]) -> Result<PathBuf, String> {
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

pub fn show(page: &str, id: Option<&str>) -> Result<String, String> {
    let app = APP.get().ok_or("Konto is still starting")?;
    let path = match id {
        Some(id) if !matches!(page, "dashboard" | "reports") => format!("/{page}/{id}"),
        _ => format!("/{page}"),
    };
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(path.clone());
    crate::tray::show(app);
    app.emit("assistant-page", ()).map_err(|e| e.to_string())?;
    Ok(path)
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
