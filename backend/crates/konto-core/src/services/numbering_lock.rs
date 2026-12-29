use tokio::sync::{Mutex, MutexGuard};

/// Serializes "read the highest number, then store the next one", so two
/// requests at the same moment cannot be given the same document number. The
/// unique indexes from migration 000093 are the backstop.
static NUMBERING: Mutex<()> = Mutex::const_new(());

/// Hold the returned guard until the number has been written.
pub async fn lock_numbering() -> MutexGuard<'static, ()> {
    NUMBERING.lock().await
}
