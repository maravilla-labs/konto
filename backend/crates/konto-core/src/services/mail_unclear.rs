//! Emails a provider never confirmed. If somebody sends the same one again, it
//! gets the same id, so the provider does not send it twice. Every other email
//! gets a new id: sending an invoice again on purpose must work.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Brevo keeps ids for 30 minutes (15 in older documentation), Resend for a day.
const KEEP: Duration = Duration::from_secs(30 * 60);

static UNCLEAR: LazyLock<Mutex<HashMap<String, (String, Instant)>>> = LazyLock::new(Mutex::default);

fn unclear() -> MutexGuard<'static, HashMap<String, (String, Instant)>> {
    let mut all = UNCLEAR.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|_, (_, since)| since.elapsed() < KEEP);
    all
}

/// The id to send with, and whether this is another attempt.
pub fn id(email: &str) -> (String, bool) {
    match unclear().get(email) {
        Some((id, _)) => (id.clone(), true),
        None => (Uuid::new_v4().to_string(), false),
    }
}

pub fn remember(email: String, id: String) {
    unclear().entry(email).or_insert((id, Instant::now()));
}

pub fn forget(email: &str) {
    unclear().remove(email);
}
