//! Backup and restore commands. The work is done by the `konto-backup` crate.

use konto_backup::{BackupError, BackupInfo, BackupState, Source};
use konto_crypto::KeyResolver;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Mutex, TryLockError};

/// `code` is translated by the frontend; `detail` is for support.
#[derive(Serialize)]
pub struct Failure {
    code: &'static str,
    detail: String,
}

impl Failure {
    fn internal(detail: impl ToString) -> Self {
        Self { code: "internal", detail: detail.to_string() }
    }
}

impl From<BackupError> for Failure {
    fn from(e: BackupError) -> Self {
        Self { code: e.code(), detail: e.to_string() }
    }
}

/// One backup or restore at a time.
static BUSY: Mutex<()> = Mutex::new(());

/// Run `work` off the UI thread.
async fn blocking<T: Send + 'static>(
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

#[tauri::command]
pub async fn backup_create(path: PathBuf, password: String) -> Result<(), Failure> {
    blocking(move || {
        let (rt, dir) = crate::server::context().map_err(Failure::internal)?;
        let dek = crate::session::unlocked_dek()
            .ok_or_else(|| Failure::internal("the database is locked"))?;
        let public_dir = crate::server::public_dir(dir);
        let source = Source {
            data_dir: dir,
            dek: &dek,
            public_dir: public_dir.as_deref(),
            app_version: env!("CARGO_PKG_VERSION"),
        };
        rt.block_on(konto_backup::create_backup(&source, &path, &password))?;
        Ok(())
    })
    .await
}

/// Check the password and say which company and date the backup is for.
#[tauri::command]
pub async fn backup_inspect(path: PathBuf, password: String) -> Result<BackupInfo, Failure> {
    blocking(move || Ok(konto_backup::inspect_backup(&path, &password)?)).await
}

/// Check the whole backup and prepare it. The data is exchanged at the next
/// start, so the frontend calls `restart_app` when this succeeds. Also works
/// while the app is locked or failed to start.
#[tauri::command]
pub async fn backup_restore(path: PathBuf, password: String) -> Result<(), Failure> {
    blocking(move || {
        let (rt, dir) = crate::server::context().map_err(Failure::internal)?;
        let resolver = KeyResolver::new(dir);
        let key = resolver
            .restore_key(crate::session::unlocked_dek())
            .map_err(Failure::internal)?;
        let staged = rt.block_on(konto_backup::stage_restore(dir, &path, &password, &key.dek))?;
        resolver.commit_restore_key(&key).map_err(Failure::internal)?;
        staged.activate(key.keystore.as_ref())?;
        rt.block_on(crate::session::close_database());
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) {
    app.restart();
}
