use chrono::{DateTime, Utc};
use konto_crypto::{aead, Dek};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use zeroize::Zeroizing;

use crate::error::{BackupError, Result};
use crate::files::{self, Cleanup, PublicFile};
use crate::format::{self, Kind, Manifest, Writer, MAX_FILE};
use crate::{database, reminder, DB_FILE, UPLOADS_DIR};

/// Shortest accepted backup password, in characters. Backups end up on USB
/// sticks and cloud drives, where guessing is not rate limited.
pub const MIN_PASSWORD_LEN: usize = 10;

const TMP_DIR: &str = "backup-tmp";

/// What to back up.
pub struct Source<'a> {
    pub data_dir: &'a Path,
    /// The device key of the database and the uploads.
    pub dek: &'a Dek,
    /// Files the server serves as `/uploads` (logo, avatars).
    pub public_dir: Option<&'a Path>,
    pub app_version: &'a str,
}

/// A finished backup.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub created_at: DateTime<Utc>,
    /// Files left out because of their type. The user must be told.
    pub skipped: Vec<String>,
}

/// Write a backup to `dest`, replacing an existing file only once the new one is
/// complete and has been read back. The app may stay in use. Not to be called
/// twice at the same time for one data directory.
pub async fn create_backup(source: &Source<'_>, dest: &Path, password: &str) -> Result<Created> {
    let created = create_copy(source, dest, password).await?;
    if let Err(e) = reminder::record_backup(source.data_dir, created.created_at) {
        tracing::warn!("Could not record the backup date: {e}");
    }
    Ok(created)
}

/// Like [`create_backup`] for a file nobody keeps, so it does not count as one.
pub async fn create_copy(source: &Source<'_>, dest: &Path, password: &str) -> Result<Created> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(BackupError::PasswordTooShort);
    }
    let folder = dest.parent().ok_or(BackupError::BadLocation)?;
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    if folder.canonicalize()?.starts_with(source.data_dir.canonicalize()?) {
        return Err(BackupError::BadLocation);
    }

    let tmp = source.data_dir.join(TMP_DIR);
    files::remove(&tmp)?;
    let _tmp = Cleanup::new(&tmp);
    fs::create_dir(&tmp)?;

    // The snapshot comes first: a file added later is merely not referenced.
    let db_key = Dek::generate()?;
    let snapshot = tmp.join(DB_FILE);
    let company =
        database::snapshot(&source.data_dir.join(DB_FILE), source.dek, &snapshot, &db_key).await?;

    let created_at = Utc::now();
    let manifest = Manifest {
        created_at,
        app_version: source.app_version.to_string(),
        company,
        db_key: Zeroizing::new(db_key.to_hex()),
    };

    let mut partial = dest.as_os_str().to_os_string();
    partial.push(".partial");
    let partial = Path::new(&partial);
    files::remove(partial)?;
    let file = OpenOptions::new().write(true).create_new(true).open(partial)?;
    let mut cleanup = Cleanup::new(partial);

    let mut out = format::begin(file, password, &manifest)?;
    let mut db = File::open(&snapshot)?;
    let size = db.metadata()?.len();
    format::write_entry(&mut out, Kind::Database, "", size, &mut db)?;
    let mut count = 1;
    let mut skipped = Vec::new();
    count += add_files(&mut out, Kind::Upload, &source.data_dir.join(UPLOADS_DIR), source.dek, &mut skipped)?;
    if let Some(dir) = source.public_dir {
        count += add_files(&mut out, Kind::Public, dir, source.dek, &mut skipped)?;
    }
    drop(format::finish(out, count)?);

    // Read the finished file back: a bad stick should show up now, not in years.
    let (reader, _) = format::open(partial, password)?;
    format::read_entries(reader, |_, _, _, data| {
        io::copy(data, &mut io::sink())?;
        Ok(())
    })?;

    fs::rename(partial, dest)?;
    cleanup.keep();
    files::sync_dir(folder);
    Ok(Created { created_at, skipped })
}

fn add_files(
    out: &mut Writer,
    kind: Kind,
    root: &Path,
    dek: &Dek,
    skipped: &mut Vec<String>,
) -> Result<u64> {
    let mut count = 0;
    for rel in files::list_files(root)? {
        // The public directory is relative to the working directory, which may
        // hold files that are not ours.
        if kind == Kind::Public {
            match files::public_file(&rel) {
                PublicFile::Known(_) => {}
                PublicFile::Foreign => continue,
                PublicFile::WrongType => {
                    skipped.push(rel);
                    continue;
                }
            }
        }
        let blob = match fs::read(root.join(&rel)) {
            Ok(blob) => Zeroizing::new(blob),
            // Deleted in the app since the directory was listed.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        // As in EncryptedStorage: what does not authenticate is a file from
        // before encryption was introduced.
        let plain = aead::open(dek.as_bytes(), &blob).map_or(blob, Zeroizing::new);
        let size = plain.len() as u64;
        if size > MAX_FILE {
            return Err(BackupError::Io(io::Error::other(format!("file too large: {rel}"))));
        }
        format::write_entry(out, kind, &rel, size, &mut plain.as_slice())?;
        count += 1;
    }
    Ok(count)
}
