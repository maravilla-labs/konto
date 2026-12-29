use crate::backup::{authorize_admin, authorize_replace, Failure};
use std::sync::atomic::{AtomicU16, Ordering};

static SERVER_PORT: AtomicU16 = AtomicU16::new(0);

pub fn set_server_port(port: u16) {
    SERVER_PORT.store(port, Ordering::Relaxed);
}

/// The server for the books on this computer; 0 while it does not run.
pub fn local_port() -> u16 {
    SERVER_PORT.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn get_server_address() -> String {
    // Connected to a hosted Konto, the screens talk to it through the relay.
    crate::cloud::relay_address().unwrap_or_else(|| format!("http://127.0.0.1:{}", local_port()))
}

#[tauri::command]
pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

// ---- Encryption at rest ----

/// Current encryption mode and unlock state (drives the unlock gate + settings).
#[tauri::command]
pub fn crypto_status() -> Result<crate::server::CryptoStatus, String> {
    crate::server::status()
}

/// Unlock the database with the master password and start the server.
#[tauri::command]
pub fn crypto_unlock(password: String) -> Result<u16, String> {
    let port = crate::server::unlock(&password)?;
    set_server_port(port);
    Ok(port)
}

/// Enable a master password (switches from transparent keychain mode).
#[tauri::command]
pub fn crypto_enable_password(token: Option<String>, password: String) -> Result<(), Failure> {
    require_admin(token.as_deref())?;
    crate::server::enable_password(&password).map_err(Failure::internal)
}

/// Change the master password.
#[tauri::command]
pub fn crypto_change_password(
    token: Option<String>,
    old_password: String,
    new_password: String,
) -> Result<(), Failure> {
    require_admin(token.as_deref())?;
    crate::server::change_password(&old_password, &new_password).map_err(Failure::internal)
}

/// Disable the master password (back to transparent keychain mode).
#[tauri::command]
pub fn crypto_disable_password(token: Option<String>, password: String) -> Result<(), Failure> {
    require_admin(token.as_deref())?;
    crate::server::disable_password(&password).map_err(Failure::internal)
}

fn require_admin(token: Option<&str>) -> Result<(), Failure> {
    let (rt, _) = crate::server::context().map_err(Failure::internal)?;
    rt.block_on(authorize_admin(token))
}

/// Delete the database and start again with an empty one.
#[tauri::command]
pub fn reset_database(app: tauri::AppHandle, token: Option<String>) -> Result<(), Failure> {
    let (rt, dir) = crate::server::context().map_err(Failure::internal)?;
    rt.block_on(authorize_replace(token.as_deref()))?;
    rt.block_on(crate::session::close_database());
    for ext in ["", "-wal", "-shm"] {
        let path = dir.join(format!("maravilla.db{ext}"));
        if path.exists() {
            std::fs::remove_file(&path).map_err(Failure::internal)?;
        }
    }
    // Restart so that the server creates a fresh database.
    app.restart();
}
