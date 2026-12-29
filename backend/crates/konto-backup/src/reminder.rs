use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::{BackupError, Result};
use crate::DB_FILE;

/// Kept outside the database so that restoring old data does not reset it.
const STATE_FILE: &str = "backup-state.json";
const REMIND_AFTER_DAYS: i64 = 30;
/// A new installation gets a week before the first reminder.
const GRACE_DAYS: i64 = 7;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupState {
    pub last_backup_at: Option<DateTime<Utc>>,
    /// No recent backup: the app should remind the user.
    #[serde(default)]
    pub overdue: bool,
}

pub(crate) fn record_backup(data_dir: &Path, at: DateTime<Utc>) -> Result<()> {
    let state = BackupState { last_backup_at: Some(at), overdue: false };
    let json = serde_json::to_vec(&state).map_err(|e| BackupError::Io(e.into()))?;
    let tmp = data_dir.join("backup-state.json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, data_dir.join(STATE_FILE))?;
    Ok(())
}

/// When the last backup was made here and whether another one is due.
pub fn backup_state(data_dir: &Path, now: DateTime<Utc>) -> BackupState {
    let last_backup_at = std::fs::read(data_dir.join(STATE_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<BackupState>(&b).ok())
        .and_then(|s| s.last_backup_at);
    let overdue = match last_backup_at {
        Some(at) => now - at > Duration::days(REMIND_AFTER_DAYS),
        None => std::fs::metadata(data_dir.join(DB_FILE))
            .and_then(|m| m.created())
            .map_or(true, |t| now - DateTime::<Utc>::from(t) > Duration::days(GRACE_DAYS)),
    };
    BackupState { last_backup_at, overdue }
}
