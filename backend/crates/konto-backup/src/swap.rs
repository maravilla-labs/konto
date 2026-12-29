//! Exchanges the current data for restored data at application start.
//!
//! A journal file drives it. Until the journal exists the staging directory is
//! only leftovers. Once it exists, every step is a rename that is skipped if it
//! was already done, so an interrupted run continues at the next start. The
//! former data goes to `before-restore-<unix time>`, still encrypted, and comes
//! back if the restored data does not start.

use chrono::Utc;
use konto_crypto::{aead, Dek};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::database::with_suffix;
use crate::error::{BackupError, Result};
use crate::files::{self, PublicFile};
use crate::{DB_FILE, UPLOADS_DIR};

pub(crate) const STAGING_DIR: &str = "restore-staging";
/// Files for the public directory, encrypted until they are put there.
pub(crate) const PUBLIC_DIR: &str = "public";
const JOURNAL: &str = "restore.json";
const DISCARD_DIR: &str = "discard";
const PREVIOUS_PREFIX: &str = "before-restore-";
const KEEP_PREVIOUS_SECS: i64 = 30 * 86_400;
const MAX_ATTEMPTS: u32 = 3;
const KEYSTORE: &str = "keystore.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Apply,
    Installed,
    Rollback,
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    phase: Phase,
    previous: i64,
    attempts: u32,
}

impl Journal {
    fn load(data_dir: &Path) -> Result<Option<Self>> {
        match fs::read(data_dir.join(JOURNAL)) {
            Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| BackupError::Io(e.into())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(BackupError::Io(e)),
        }
    }

    fn save(&self, data_dir: &Path) -> Result<()> {
        let json = serde_json::to_vec(self).map_err(|e| BackupError::Io(e.into()))?;
        let tmp = data_dir.join("restore.json.tmp");
        fs::write(&tmp, json)?;
        fs::OpenOptions::new().write(true).open(&tmp)?.sync_all()?;
        fs::rename(&tmp, data_dir.join(JOURNAL))?;
        files::sync_dir(data_dir);
        Ok(())
    }
}

/// Renames files; tests replace it to stop after any number of steps.
type Rename<'a> = &'a mut dyn FnMut(&Path, &Path) -> io::Result<()>;

pub(crate) fn is_pending(data_dir: &Path) -> bool {
    data_dir.join(JOURNAL).exists()
}

pub(crate) fn request(data_dir: &Path) -> Result<()> {
    Journal { phase: Phase::Apply, previous: Utc::now().timestamp(), attempts: 0 }.save(data_dir)
}

/// Call first at every start, before the key store or database is read. Puts
/// restored data in place if a restore is waiting, and tidies up otherwise.
/// After an error the former data is back in place, unless that failed too.
pub fn on_start(data_dir: &Path) -> Result<()> {
    let rename: Rename = &mut |from, to| fs::rename(from, to);
    match Journal::load(data_dir)? {
        None => {
            files::remove(&data_dir.join(STAGING_DIR))?;
            files::remove(&data_dir.join("backup-tmp"))?;
            prune(data_dir, Utc::now().timestamp());
            Ok(())
        }
        Some(j) if j.phase == Phase::Apply => {
            let result = apply(data_dir, j, rename);
            if result.is_err() {
                undo(data_dir)?;
            }
            result
        }
        Some(j) if j.phase == Phase::Rollback => rollback(data_dir, j, rename),
        Some(_) => Ok(()),
    }
}

/// Call before opening the database. Counts starts with restored data that did
/// not get as far as [`started`]; after a few the former data is brought back
/// and an error returned.
pub fn starting(data_dir: &Path) -> Result<()> {
    let Some(mut j) = Journal::load(data_dir)? else { return Ok(()) };
    if j.attempts >= MAX_ATTEMPTS {
        undo(data_dir)?;
        return Err(BackupError::db("the app repeatedly stopped while opening the restored data"));
    }
    j.attempts += 1;
    j.save(data_dir)
}

/// Bring the former data back. Returns false if no restore was in progress.
pub fn undo(data_dir: &Path) -> Result<bool> {
    let Some(j) = Journal::load(data_dir)? else { return Ok(false) };
    rollback(data_dir, j, &mut |from, to| fs::rename(from, to))?;
    Ok(true)
}

/// Call once the app runs with its data. Completes a restore; the former data is
/// kept for another 30 days.
pub fn started(data_dir: &Path, dek: &Dek, public_dir: Option<&Path>) -> Result<()> {
    let Some(j) = Journal::load(data_dir)? else { return Ok(()) };
    let public = data_dir.join(STAGING_DIR).join(PUBLIC_DIR);
    let saved = previous_dir(data_dir, &j).join(PUBLIC_DIR);
    if let Some(target) = public_dir {
        // Logo and avatars only: not worth failing a restore over. The journal
        // must go in any case, or later starts would count as failed.
        let names = files::list_files(&public).unwrap_or_else(|e| {
            tracing::warn!("Could not read the restored public files: {e}");
            Vec::new()
        });
        for rel in names {
            if let Err(e) = publish(&public, target, &saved, &rel, dek) {
                tracing::warn!("Could not restore {rel}: {e}");
            }
        }
    }
    fs::remove_file(data_dir.join(JOURNAL))?;
    files::sync_dir(data_dir);
    if let Err(e) = files::remove(&data_dir.join(STAGING_DIR)) {
        tracing::warn!("Could not remove the restore directory: {e}");
    }
    tracing::info!("Restore completed");
    Ok(())
}

/// Put one file into the public directory, saving the one it replaces. Both
/// stay encrypted; the replaced one may be from before that was so.
fn publish(from: &Path, to: &Path, saved: &Path, rel: &str, dek: &Dek) -> Result<()> {
    let PublicFile::Known(path) = files::public_file(rel) else {
        return Err(BackupError::Damaged("unexpected public file".into()));
    };
    let sealed = fs::read(from.join(&path))?;
    let new = aead::open(dek.as_bytes(), &sealed)?;
    files::refuse_links(to, &path)?;
    if let Ok(old) = fs::read(to.join(&path)) {
        let old = aead::open(dek.as_bytes(), &old).unwrap_or(old);
        if old == new {
            return Ok(());
        }
        files::write_below(saved, &path, &aead::seal(dek.as_bytes(), &old)?)?;
    }
    files::write_below(to, &path, &sealed)
}

fn previous_dir(data_dir: &Path, j: &Journal) -> PathBuf {
    data_dir.join(format!("{PREVIOUS_PREFIX}{}", j.previous))
}

/// The database with its sidecars, sidecars first: while the database itself is
/// still in place, all of them belong to it.
fn db_files(dir: &Path) -> [PathBuf; 4] {
    let db = dir.join(DB_FILE);
    ["-wal", "-shm", "-journal", ""].map(|s| with_suffix(&db, s))
}

fn move_db(from: &Path, to: &Path, rename: Rename) -> io::Result<()> {
    for (from, to) in db_files(from).iter().zip(&db_files(to)) {
        if from.exists() {
            rename(from, to)?;
        }
    }
    Ok(())
}

fn apply(data_dir: &Path, mut j: Journal, rename: Rename) -> Result<()> {
    let staging = data_dir.join(STAGING_DIR);
    let previous = previous_dir(data_dir, &j);
    fs::create_dir_all(&previous)?;

    // An item still in staging has not been installed yet.
    if staging.join(DB_FILE).exists() {
        move_db(data_dir, &previous, rename)?;
        rename(&staging.join(DB_FILE), &data_dir.join(DB_FILE))?;
    }
    for item in [UPLOADS_DIR, KEYSTORE] {
        let (new, live, old) = (staging.join(item), data_dir.join(item), previous.join(item));
        if new.exists() {
            if live.exists() {
                rename(&live, &old)?;
            }
            rename(&new, &live)?;
        }
    }
    files::sync_dir(&previous);
    files::sync_dir(data_dir);
    j.phase = Phase::Installed;
    j.save(data_dir)
}

fn rollback(data_dir: &Path, mut j: Journal, rename: Rename) -> Result<()> {
    j.phase = Phase::Rollback;
    j.save(data_dir)?;
    let staging = data_dir.join(STAGING_DIR);
    let discard = staging.join(DISCARD_DIR);
    let previous = previous_dir(data_dir, &j);
    fs::create_dir_all(&discard)?;

    // The restored item is live if it is in neither staging nor discard.
    let restored_is_live =
        |item: &str| !staging.join(item).exists() && !discard.join(item).exists();
    if restored_is_live(DB_FILE) {
        move_db(data_dir, &discard, rename)?;
    }
    move_db(&previous, data_dir, rename)?;
    for item in [UPLOADS_DIR, KEYSTORE] {
        let (live, old) = (data_dir.join(item), previous.join(item));
        // The key store is only replaced when unlocking changes.
        let replaced = item != KEYSTORE || old.exists();
        if replaced && restored_is_live(item) && live.exists() {
            rename(&live, &discard.join(item))?;
        }
        if old.exists() {
            rename(&old, &live)?;
        }
    }
    files::sync_dir(data_dir);
    fs::remove_file(data_dir.join(JOURNAL))?;
    files::sync_dir(data_dir);
    // Leftovers are harmless; the next start removes them.
    let _ = files::remove(&staging);
    let _ = fs::remove_dir(&previous);
    tracing::warn!("Restore undone, former data is back in place");
    Ok(())
}

/// Remove former data after 30 days.
fn prune(data_dir: &Path, now: i64) {
    let Ok(entries) = fs::read_dir(data_dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let time = name.to_str().and_then(|n| n.strip_prefix(PREVIOUS_PREFIX));
        let time = time.and_then(|t| t.parse::<i64>().ok());
        if time.is_some_and(|t| now - t > KEEP_PREVIOUS_SECS)
            && let Err(e) = files::remove(&entry.path())
        {
            tracing::warn!("Could not remove old data: {e}");
        }
    }
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
