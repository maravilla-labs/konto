use tokio::sync::{Mutex, MutexGuard};

/// Serializes "read what is open, book it, store the new status" of invoices and
/// expenses.
/// Otherwise a double click or a repeated request could book a payment twice.
static SETTLING: Mutex<()> = Mutex::const_new(());

/// Serializes the matching of bank transactions, so that one transaction cannot
/// pay two invoices or expenses.
static MATCHING: Mutex<()> = Mutex::const_new(());

/// Hold the guard until the status is written. Taken by the functions that
/// change it, never by their callers. The lock for numbers may follow, not precede.
pub async fn lock_settling() -> MutexGuard<'static, ()> {
    SETTLING.lock().await
}

/// Taken before `lock_settling`, which paying the matched invoice needs.
pub async fn lock_matching() -> MutexGuard<'static, ()> {
    MATCHING.lock().await
}
