//! New versions of the app, from the address in `tauri.conf.json`. Each is
//! signed; the updater refuses anything else.

use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<String>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    Ok(found.map(|update| update.version))
}

/// Starts the new version when it is installed.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let update = found.ok_or("no new version")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| {
        tracing::error!("Update failed: {e}");
        e.to_string()
    })?;
    app.restart();
}
