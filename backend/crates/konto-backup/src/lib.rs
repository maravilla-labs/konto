//! Backup and restore of a Konto data directory (database and uploaded files).
//!
//! A backup is one password-protected file, independent of the device key, so it
//! can be restored on another computer:
//!
//! ```text
//! "KONTOBAK" | format version u16 | header length u32 | header JSON |
//! encrypted stream: manifest, database, files, end marker
//! ```
//!
//! The header holds the Argon2id parameters and the random per-backup key,
//! wrapped by the password. The stream (see [`konto_crypto::stream`]) detects any
//! change, and the header is authenticated with it.
//!
//! Restoring has two halves. [`stage_restore`] reads and checks the whole file
//! and builds the new data next to the current data, which it never touches.
//! After [`StagedRestore::activate`] the next start swaps the two through
//! [`swap`], which can be interrupted at any point and undone.
//!
//! The functions do blocking file work; call them from a blocking context.

mod create;
mod database;
mod error;
mod files;
mod format;
mod reminder;
mod restore;
pub mod swap;

pub use create::{create_backup, create_copy, Created, Source, MIN_PASSWORD_LEN};
pub use error::{BackupError, Result};
pub use reminder::{backup_state, BackupState};
pub use restore::{inspect_backup, stage_restore, BackupInfo, StagedRestore};

/// Database file inside the data directory.
pub const DB_FILE: &str = "maravilla.db";
/// Encrypted uploads inside the data directory.
pub const UPLOADS_DIR: &str = "uploads";
/// Suggested file extension.
pub const EXTENSION: &str = "kontobackup";
