//! Backup and restore commands. The work is done by the `konto-backup` crate.

use crate::session::{self, State};
use konto_backup::{BackupError, BackupInfo, BackupState, Created, Source};
use konto_common::error::AppError;
use konto_core::auth::admin::{require_admin_token, require_admin_token_or_setup};
use konto_crypto::KeyResolver;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError, TryLockError};
use tauri::{WebviewWindow, Wry};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

/// `code` is translated by the frontend; `detail` is for support.
#[derive(Serialize)]
pub struct Failure {
    pub code: &'static str,
    pub detail: String,
}

impl Failure {
    pub fn internal(detail: impl ToString) -> Self {
        Self { code: "internal", detail: detail.to_string() }
    }
}

impl From<BackupError> for Failure {
    fn from(e: BackupError) -> Self {
        Self { code: e.code(), detail: e.to_string() }
    }
}

impl From<AppError> for Failure {
    fn from(e: AppError) -> Self {
        let code = match e {
            AppError::Unauthorized(_) | AppError::Forbidden(_) => "forbidden",
            _ => "internal",
        };
        Self { code, detail: e.to_string() }
    }
}

/// One backup or restore at a time.
static BUSY: Mutex<()> = Mutex::new(());

/// Run `work` off the UI thread.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    let run = move || {
        let _guard = match BUSY.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Err(Failure { code: "busy", detail: String::new() });
            }
        };
        work()
    };
    tauri::async_runtime::spawn_blocking(run).await.map_err(Failure::internal)?
}

#[tauri::command]
pub fn backup_status() -> Result<BackupState, Failure> {
    let (_, dir) = crate::server::context().map_err(Failure::internal)?;
    Ok(konto_backup::backup_state(dir, chrono::Utc::now()))
}

/// The backup the user picked. The webview only learns its name: it can neither
/// name a file to read nor one to write.
static CHOSEN: Mutex<Option<PathBuf>> = Mutex::new(None);

fn chosen() -> Result<PathBuf, Failure> {
    let chosen = CHOSEN.lock().unwrap_or_else(PoisonError::into_inner).clone();
    chosen.ok_or_else(|| Failure::internal("no file chosen"))
}

fn file_dialog(window: &WebviewWindow) -> FileDialogBuilder<Wry> {
    let dialog = window.dialog().file().set_parent(window);
    dialog.add_filter("Konto Backup", &[konto_backup::EXTENSION])
}

/// Only a signed-in administrator may take a copy of all data or change how it
/// is locked.
pub async fn authorize_admin(token: Option<&str>) -> Result<(), Failure> {
    match session::state() {
        State::Running(s) => Ok(require_admin_token(&s.db, &s.jwt, token).await?),
        _ => Err(Failure::internal("the database is not open")),
    }
}

/// Replacing or deleting the data needs an administrator too, except when nobody can sign
/// in: the app is locked, failed to start or is not set up yet.
pub async fn authorize_replace(token: Option<&str>) -> Result<(), Failure> {
    match session::state() {
        State::Running(s) => Ok(require_admin_token_or_setup(&s.db, &s.jwt, token).await?),
        State::Locked | State::Failed => Ok(()),
        State::Starting => Err(Failure { code: "busy", detail: String::new() }),
    }
}

/// Ask where to save and write the backup. `None` if the user cancelled.
#[tauri::command]
pub async fn backup_create(
    window: WebviewWindow,
    token: Option<String>,
    password: String,
) -> Result<Option<Created>, Failure> {
    blocking(move || {
        let (rt, dir) = crate::server::context().map_err(Failure::internal)?;
        rt.block_on(authorize_admin(token.as_deref()))?;
        let dek = session::unlocked_dek()
            .ok_or_else(|| Failure::internal("the database is locked"))?;
        let day = chrono::Local::now().format("%Y-%m-%d");
        let name = format!("konto-{day}.{}", konto_backup::EXTENSION);
        let Some(target) = file_dialog(&window).set_file_name(name).blocking_save_file() else {
            return Ok(None);
        };
        let target = target.into_path().map_err(Failure::internal)?;
        let public_dir = crate::server::public_dir(dir);
        let source = Source {
            data_dir: dir,
            dek: &dek,
            public_dir: public_dir.as_deref(),
            app_version: env!("CARGO_PKG_VERSION"),
        };
        Ok(Some(rt.block_on(konto_backup::create_backup(&source, &target, &password))?))
    })
    .await
}

/// Let the user pick a backup and return its name, or `None` if cancelled.
#[tauri::command]
pub async fn backup_choose(window: WebviewWindow) -> Result<Option<String>, Failure> {
    blocking(move || {
        let Some(file) = file_dialog(&window).blocking_pick_file() else { return Ok(None) };
        let path = file.into_path().map_err(Failure::internal)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
        Ok(name)
    })
    .await
}

/// Check the password and say which company and date the chosen backup is for.
#[tauri::command]
pub async fn backup_inspect(password: String) -> Result<BackupInfo, Failure> {
    blocking(move || Ok(konto_backup::inspect_backup(&chosen()?, &password)?)).await
}

/// Check the whole chosen backup and prepare it. The data is exchanged at the
/// next start, so the frontend calls `restart_app` when this succeeds.
#[tauri::command]
pub async fn backup_restore(token: Option<String>, password: String) -> Result<(), Failure> {
    blocking(move || {
        let (rt, dir) = crate::server::context().map_err(Failure::internal)?;
        rt.block_on(authorize_replace(token.as_deref()))?;
        let file = chosen()?;
        let resolver = KeyResolver::new(dir);
        let key = resolver.restore_key(session::unlocked_dek()).map_err(Failure::internal)?;
        let staged = rt.block_on(konto_backup::stage_restore(dir, &file, &password, &key.dek))?;
        resolver.commit_restore_key(&key).map_err(Failure::internal)?;
        staged.activate(key.keystore.as_ref())?;
        rt.block_on(session::close_database());
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) {
    app.restart();
}
