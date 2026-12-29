//! What the running app holds for desktop commands: how far it has started, the
//! data key, and the server's database and token service.

use konto_core::auth::jwt::JwtService;
use konto_crypto::Dek;
use sea_orm::DatabaseConnection;
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone)]
pub struct Server {
    pub db: DatabaseConnection,
    pub jwt: Arc<JwtService>,
}

#[derive(Clone)]
pub enum State {
    Starting,
    /// Waiting for the master password.
    Locked,
    /// The app could not start and shows an error.
    Failed,
    Running(Server),
}

static STATE: Mutex<State> = Mutex::new(State::Starting);
/// Set before the database opens, so a restore keeps the key even if opening
/// fails.
static DEK: Mutex<Option<Dek>> = Mutex::new(None);

pub fn state() -> State {
    STATE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn set_state(state: State) {
    *STATE.lock().unwrap_or_else(PoisonError::into_inner) = state;
}

/// The data key, if the database is unlocked.
pub fn unlocked_dek() -> Option<Dek> {
    DEK.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn set_dek(dek: &Dek) {
    *DEK.lock().unwrap_or_else(PoisonError::into_inner) = Some(dek.clone());
}

static SCHEDULERS: Mutex<Vec<tokio::task::JoinHandle<()>>> = Mutex::new(Vec::new());

/// Recurring invoices and reminders. Call within the server's runtime.
pub fn start_schedulers(db: &DatabaseConnection) {
    stop_schedulers();
    let running = konto_server::startup::spawn_schedulers(db);
    SCHEDULERS.lock().unwrap_or_else(PoisonError::into_inner).extend(running);
}

pub fn stop_schedulers() {
    for task in SCHEDULERS.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
        task.abort();
    }
}

/// Close the database so its file can be replaced (Windows locks open files).
/// The app is of no use afterwards and must restart.
pub async fn close_database() {
    if let State::Running(server) = state()
        && let Err(e) = server.db.close().await
    {
        tracing::warn!("Could not close the database: {e}");
    }
}
