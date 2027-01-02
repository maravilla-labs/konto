//! Whether this process only reads, see `konto_server::access::make_read_only`.
//! What would otherwise save a default on first reading hands it out unsaved.

use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// For the whole process, and not to be undone.
pub fn turn_on() {
    ON.store(true, Ordering::Relaxed);
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}
