use crate::session::{self, Server, State};
use konto_common::config::AppConfig;
use konto_core::services::storage::encrypted::{encrypt_existing_dir, EncryptedStorage};
use konto_core::services::storage::local::LocalStorage;
use konto_crypto::secret::resolve_jwt_secret;
use konto_crypto::{Dek, Keychain, KeyResolver, KeyStatus, DEFAULT_SERVICE};
use konto_db::connection::establish_sqlite;
use konto_db::encrypt_migrate::{encrypt_existing_database, is_plaintext_sqlite};
use konto_server::startup;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Holds what the unlock/management commands need after `setup()` returns:
/// the leaked tokio runtime (to start the server later) and the data dir.
struct CryptoManager {
    rt: &'static tokio::runtime::Runtime,
    app_data_dir: PathBuf,
}

static MANAGER: OnceLock<CryptoManager> = OnceLock::new();

/// The runtime and data directory, for work outside this module.
pub fn context() -> Result<(&'static tokio::runtime::Runtime, &'static Path), String> {
    let mgr = MANAGER.get().ok_or("crypto not initialized")?;
    Ok((mgr.rt, &mgr.app_data_dir))
}

/// Where the server keeps the logo and avatars: `uploads` in the working
/// directory, next to neither the database nor the encrypted uploads.
pub fn public_dir(app_data_dir: &Path) -> Option<PathBuf> {
    let dir = std::env::current_dir().ok()?.join("uploads");
    (dir != app_data_dir.join("uploads")).then_some(dir)
}

/// The server writes the logo and avatars below the working directory. Started
/// from the Finder that is `/`, where nothing can be written, so the app uses a
/// folder of its own. Pictures from where it worked before are copied.
fn use_own_folder(app_data_dir: &Path) -> std::io::Result<()> {
    let own = app_data_dir.join("files");
    let before = std::env::current_dir().ok().map(|dir| dir.join("uploads"));
    if !own.exists() {
        std::fs::create_dir_all(own.join("uploads/avatars"))?;
        if let Some(before) = before {
            for place in ["", "avatars", "receipts"] {
                copy_pictures(&before.join(place), &own.join("uploads").join(place), place.is_empty())?;
            }
        }
    }
    std::env::set_current_dir(own)
}

fn copy_pictures(from: &Path, to: &Path, logo_only: bool) -> std::io::Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    for entry in entries {
        let entry = entry?;
        let is_logo = entry.file_name().to_string_lossy().starts_with("logo.");
        if entry.file_type()?.is_file() && (is_logo || !logo_only) {
            std::fs::create_dir_all(to)?;
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Set when boot-time initialization failed. The window still opens; the
/// frontend reads this through `crypto_status` and renders an error screen
/// instead of a half-working app.
static BOOT_ERROR: OnceLock<String> = OnceLock::new();

pub fn set_boot_error(message: String) {
    session::set_state(State::Failed);
    let _ = BOOT_ERROR.set(message);
}

fn boot_error() -> Option<String> {
    BOOT_ERROR.get().cloned()
}

/// Result of the initial boot-time key resolution.
pub enum InitOutcome {
    /// Server is up on this port (env/keychain mode or first run).
    Ready(u16),
    /// Master-password mode: the DB stays locked until `unlock()` succeeds.
    Locked,
}

/// Current encryption state, surfaced to the frontend so it can render the
/// unlock gate and the security settings.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CryptoStatus {
    /// One of: `env`, `keychain`, `password`, `uninitialized`.
    pub mode: String,
    /// Whether the database has been unlocked (server running).
    pub unlocked: bool,
    /// Server port once unlocked, else 0.
    pub port: u16,
    /// Set when the app failed to start up; the UI shows this instead of
    /// letting the user into a session with no working backend.
    pub boot_error: Option<String>,
}

fn mode_str(status: KeyStatus) -> &'static str {
    match status {
        KeyStatus::Env => "env",
        KeyStatus::Keychain => "keychain",
        KeyStatus::Uninitialized => "uninitialized",
        KeyStatus::PasswordLocked => "password",
    }
}

/// Resolve the encryption key at boot. In env/keychain/first-run modes this
/// unlocks transparently and starts the embedded server. In master-password
/// mode it returns `Locked` without touching the database.
///
/// Every failure is returned, never panicked: this runs inside Tauri's `setup`,
/// which macOS invokes from `applicationDidFinishLaunching`. A panic there
/// cannot unwind across the Objective-C frame, so it aborts the process with
/// nothing but a crash report — see the boot-error path in `main.rs`.
pub fn init(
    rt: &'static tokio::runtime::Runtime,
    app_data_dir: PathBuf,
) -> Result<InitOutcome, String> {
    std::fs::create_dir_all(&app_data_dir)
        .map_err(|e| format!("Failed to create app data directory: {e}"))?;
    if let Err(e) = use_own_folder(&app_data_dir) {
        tracing::error!("Logo and profile pictures cannot be saved: {e}");
    }

    let _ = MANAGER.set(CryptoManager { rt, app_data_dir: app_data_dir.clone() });

    // A restore waiting from the last run goes first: it may replace the key
    // store as well as the database.
    konto_backup::swap::on_start(&app_data_dir)
        .map_err(|e| format!("Failed to put restored data in place: {e}"))?;

    let resolver = KeyResolver::new(&app_data_dir);
    let status = resolver
        .status()
        .map_err(|e| format!("Failed to read key status: {e}"))?;

    match status {
        KeyStatus::PasswordLocked => {
            tracing::info!("Database is locked (master password required)");
            session::set_state(State::Locked);
            Ok(InitOutcome::Locked)
        }
        _ => {
            let dek = resolver
                .resolve(None)
                .map_err(|e| format!("Failed to resolve encryption key: {e}"))?;
            let port = rt.block_on(start_with_dek(&app_data_dir, dek))?;
            Ok(InitOutcome::Ready(port))
        }
    }
}

/// Unlock with a master password and start the server. Returns the port.
pub fn unlock(password: &str) -> Result<u16, String> {
    // A running app must not fall back to a state in which no login is needed.
    if !matches!(session::state(), State::Locked) {
        return Err("the database is not locked".to_string());
    }
    let mgr = MANAGER.get().ok_or("crypto not initialized")?;
    let resolver = KeyResolver::new(&mgr.app_data_dir);
    let dek = resolver
        .resolve(Some(password))
        .map_err(|e| e.to_string())?;
    session::set_state(State::Starting);
    // The password was right; anything failing now is a startup failure.
    mgr.rt
        .block_on(start_with_dek(&mgr.app_data_dir, dek))
        .inspect_err(|e| set_boot_error(e.clone()))
}

/// Report the current encryption mode and unlock state.
pub fn status() -> Result<CryptoStatus, String> {
    // A boot failure takes precedence: report it even when initialization got
    // far enough for the key store to be readable, and even when it did not
    // (in which case there is no manager to inspect).
    let boot_error = boot_error();
    let Some(mgr) = MANAGER.get() else {
        return match boot_error {
            Some(err) => Ok(CryptoStatus {
                mode: "uninitialized".to_string(),
                unlocked: false,
                port: 0,
                boot_error: Some(err),
            }),
            None => Err("crypto not initialized".to_string()),
        };
    };

    let resolver = KeyResolver::new(&mgr.app_data_dir);
    let status = match resolver.status() {
        Ok(status) => status,
        // Reporting an Err here would leave the UI unable to tell "broken" from
        // "web mode" and it would open onto a backend that isn't there, so an
        // unreadable key store is reported as a boot failure instead.
        Err(e) => {
            return Ok(CryptoStatus {
                mode: "uninitialized".to_string(),
                unlocked: false,
                port: 0,
                boot_error: Some(
                    boot_error.unwrap_or_else(|| format!("Failed to read key status: {e}")),
                ),
            });
        }
    };
    let port = crate::commands::local_port();
    Ok(CryptoStatus {
        mode: mode_str(status).to_string(),
        unlocked: port != 0,
        port,
        boot_error,
    })
}

/// Enable a master password (keychain → password mode).
pub fn enable_password(password: &str) -> Result<(), String> {
    with_resolver(|r| r.enable_password(password))
}

/// Change the master password (password mode only).
pub fn change_password(old: &str, new: &str) -> Result<(), String> {
    with_resolver(|r| r.change_password(old, new))
}

/// Disable the master password (password → keychain mode).
pub fn disable_password(password: &str) -> Result<(), String> {
    with_resolver(|r| r.disable_password(password))
}

fn with_resolver<F>(f: F) -> Result<(), String>
where
    F: FnOnce(&KeyResolver) -> konto_crypto::Result<()>,
{
    let mgr = MANAGER.get().ok_or("crypto not initialized")?;
    let resolver = KeyResolver::new(&mgr.app_data_dir);
    f(&resolver).map_err(|e| e.to_string())
}

/// Start the server and complete a restore that was put in place at boot. If the
/// restored data does not start, the former data is brought back.
async fn start_with_dek(app_data_dir: &Path, dek: Dek) -> Result<u16, String> {
    use konto_backup::swap;

    swap::starting(app_data_dir).map_err(|e| format!("Your previous data was put back: {e}"))?;
    session::set_dek(&dek);
    match start_server(app_data_dir, dek.clone()).await {
        Ok((port, server)) => {
            session::set_state(State::Running(server));
            if let Err(e) = swap::started(app_data_dir, &dek, public_dir(app_data_dir).as_deref()) {
                tracing::error!("Could not complete the restore: {e}");
            }
            Ok(port)
        }
        Err(e) => match swap::undo(app_data_dir) {
            Ok(false) => Err(e),
            Ok(true) => Err(format!(
                "The restored backup could not be started. Your previous data was put back; \
                 restart the app to use it.\n\n{e}"
            )),
            Err(undo) => Err(format!("{e}\n\nPutting the previous data back also failed: {undo}")),
        },
    }
}

/// Build the encrypted DB + storage with a resolved DEK, run migrations, and
/// start the embedded Axum server. Returns the listening port and what desktop
/// commands need of the server.
async fn start_server(app_data_dir: &Path, dek: Dek) -> Result<(u16, Server), String> {
    let db_path = app_data_dir.join("maravilla.db");

    // One-time: encrypt a pre-existing plaintext database (upgrade path).
    if is_plaintext_sqlite(&db_path) {
        encrypt_existing_database(&db_path, &dek)
            .await
            .map_err(|e| format!("Failed to encrypt existing database: {e}"))?;
    }

    let db = establish_sqlite(&db_path, Some(&dek))
        .await
        .map_err(|e| format!("Failed to connect to encrypted database: {e}"))?;

    // Encrypted file storage for uploads (receipts, attachments, avatars).
    let uploads_dir = app_data_dir.join("uploads");
    std::fs::create_dir_all(&uploads_dir)
        .map_err(|e| format!("Failed to create uploads directory: {e}"))?;
    if let Err(e) = encrypt_existing_dir(&uploads_dir, &dek) {
        tracing::error!("Failed to encrypt existing uploads: {e}");
    }
    konto_core::services::public_files::use_key(&dek);
    let inner = Arc::new(LocalStorage::new(
        uploads_dir.to_str().unwrap_or("./data/uploads"),
    ));
    let storage = Arc::new(EncryptedStorage::new(inner, dek));

    // JWT secret lives in the OS keychain (migrated from secret.key if present).
    let keychain = Keychain::new(DEFAULT_SERVICE);
    let secret_path = app_data_dir.join("secret.key");
    let jwt_secret = resolve_jwt_secret(&keychain, &secret_path)
        .map_err(|e| format!("Failed to resolve JWT secret: {e}"))?;

    let config = AppConfig {
        database_url: format!("sqlite:{}?mode=rwc", db_path.display()),
        jwt_secret,
        jwt_access_expires_secs: 900,
        jwt_refresh_expires_secs: 604800,
        server_host: "127.0.0.1".to_string(),
        server_port: 0,
        // Webview origin differs per platform:
        //   macOS/Linux: tauri://localhost
        //   Windows (WebView2): http://tauri.localhost
        //   iOS:        https://tauri.localhost
        // http://localhost:5173 is the Vite dev server.
        cors_origin: "tauri://localhost,http://tauri.localhost,https://tauri.localhost,http://localhost:5173".to_string(),
    };

    // Rates of other currencies may be asked from the official source.
    konto_core::services::official_rates::enable();
    let state = startup::build_state(&config, storage, db)
        .await
        .map_err(|e| format!("Failed to run database migrations: {e}"))?;
    if !crate::cloud::moved(app_data_dir) {
        session::start_schedulers(&state.db);
    }

    let server = Server { db: state.db.clone(), jwt: state.jwt.clone() };
    let app = startup::build_app(state, &config.cors_origin);
    let port = startup::serve(app, "127.0.0.1", 0).await;

    tracing::info!("Embedded server started on port {port}");
    Ok((port, server))
}
