//! The data key and database connection the running app uses.

use konto_crypto::Dek;
use sea_orm::DatabaseConnection;
use std::sync::{Mutex, PoisonError};

/// The key and connection in use, needed for backups. The key is set before the
/// database opens, so a restore keeps it even if opening fails.
#[derive(Clone)]
struct Session {
    dek: Dek,
    db: Option<DatabaseConnection>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn current() -> Option<Session> {
    SESSION.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn set(dek: &Dek, db: Option<DatabaseConnection>) {
    let session = Session { dek: dek.clone(), db };
    *SESSION.lock().unwrap_or_else(PoisonError::into_inner) = Some(session);
}

/// The data key, if the database is unlocked.
pub fn unlocked_dek() -> Option<Dek> {
    current().map(|s| s.dek)
}

/// Close the database so its file can be replaced (Windows locks open files).
/// The app is of no use afterwards and must restart.
pub async fn close_database() {
    if let Some(db) = current().and_then(|s| s.db)
        && let Err(e) = db.close().await
    {
        tracing::warn!("Could not close the database: {e}");
    }
}
