use chrono::{DateTime, Utc};
use konto_common::paths::plain_relative_path;
use konto_crypto::{aead, Dek, Keystore};
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

use crate::error::{BackupError, Result};
use crate::files::{self, Cleanup, PublicFile};
use crate::format::{self, Kind, Manifest, MAX_FILE};
use crate::swap::{self, PUBLIC_DIR};
use crate::{database, DB_FILE, UPLOADS_DIR};

/// What a backup says about itself.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub created_at: DateTime<Utc>,
    pub app_version: String,
    pub company: Option<String>,
}

impl From<&Manifest> for BackupInfo {
    fn from(m: &Manifest) -> Self {
        Self {
            created_at: m.created_at,
            app_version: m.app_version.clone(),
            company: m.company.clone(),
        }
    }
}

/// Check the password and describe the backup, to confirm the choice before
/// restoring. The rest of the file is checked by [`stage_restore`].
pub fn inspect_backup(file: &Path, password: &str) -> Result<BackupInfo> {
    let (_, manifest) = format::open(file, password)?;
    Ok((&manifest).into())
}

/// Fully checked data waiting to replace the current data. Dropping it without
/// [`activate`](Self::activate) removes it again.
pub struct StagedRestore {
    data_dir: PathBuf,
    staging: PathBuf,
    cleanup: Cleanup,
    pub info: BackupInfo,
}

/// Read and check the whole backup and build the new data, encrypted with
/// `dek`, in a staging directory. The current data is not touched.
pub async fn stage_restore(data_dir: &Path, file: &Path, password: &str, dek: &Dek) -> Result<StagedRestore> {
    if swap::is_pending(data_dir) {
        return Err(BackupError::Pending);
    }
    let (reader, manifest) = format::open(file, password)?;
    let staging = data_dir.join(swap::STAGING_DIR);
    files::remove(&staging)?;
    let cleanup = Cleanup::new(&staging);
    fs::create_dir_all(staging.join(UPLOADS_DIR))?;

    let db_path = staging.join(DB_FILE);
    let mut databases = 0;
    format::read_entries(reader, |kind, path, size, data| match kind {
        // Still encrypted with the snapshot key, which is only in memory.
        Kind::Database => {
            databases += 1;
            let mut out = OpenOptions::new().write(true).create_new(true).open(&db_path)?;
            io::copy(data, &mut out)?;
            Ok(())
        }
        Kind::Upload => store(&staging.join(UPLOADS_DIR), path, size, data, dek),
        // A genuine backup holds nothing else; see `public_file`.
        Kind::Public if !matches!(files::public_file(path), PublicFile::Known(_)) => {
            Err(BackupError::Damaged(format!("unexpected public file {path:?}")))
        }
        Kind::Public => store(&staging.join(PUBLIC_DIR), path, size, data, dek),
        Kind::End => Ok(()),
    })?;
    if databases != 1 {
        return Err(BackupError::Damaged("the database is missing".into()));
    }

    let db_key = Dek::from_str_material(&manifest.db_key)?;
    database::adopt(&db_path, &db_key, dek).await?;
    OpenOptions::new().write(true).open(&db_path)?.sync_all()?;

    Ok(StagedRestore {
        data_dir: data_dir.to_path_buf(),
        staging,
        cleanup,
        info: (&manifest).into(),
    })
}

/// Encrypt one restored file for this device before it reaches the disk.
fn store(root: &Path, raw: &str, size: u64, data: &mut dyn Read, dek: &Dek) -> Result<()> {
    let bad_name = || BackupError::Damaged(format!("file name {raw:?}"));
    let path = root.join(plain_relative_path(raw).ok_or_else(bad_name)?);
    if size > MAX_FILE {
        return Err(BackupError::Damaged("file size".into()));
    }
    let mut plain = Zeroizing::new(Vec::new());
    data.read_to_end(&mut plain)?;
    let sealed = aead::seal(dek.as_bytes(), &plain)?;
    fs::create_dir_all(path.parent().ok_or_else(bad_name)?)?;
    let mut out = OpenOptions::new().write(true).create_new(true).open(&path)?;
    out.write_all(&sealed)?;
    out.sync_all()?;
    Ok(())
}

impl StagedRestore {
    /// Commit to the restore: the next start swaps the data. `keystore` replaces
    /// the current one if the way of unlocking changes.
    pub fn activate(mut self, keystore: Option<&Keystore>) -> Result<()> {
        if let Some(keystore) = keystore {
            keystore.save(&self.staging)?;
        }
        files::sync_dir(&self.staging);
        swap::request(&self.data_dir)?;
        self.cleanup.keep();
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A correctly encrypted backup can still come from someone hostile.
    #[test]
    fn hostile_entries_are_refused() {
        let base = std::env::temp_dir().join(format!("konto-escape-{}", std::process::id()));
        let _base = Cleanup::new(&base);
        let dir = base.join("data");
        fs::create_dir_all(&dir).unwrap();
        let file = base.join("bad.kontobackup");
        let upload = ["../evil", "../../evil", "/tmp/konto-evil", "a/../../../evil"];
        let public = ["../evil", "avatars/../../evil.png", "index.html", "logo.html", "avatars/x.svg", "receipts/x.js"];
        let upload = upload.map(|name| (Kind::Upload, name));
        let public = public.map(|name| (Kind::Public, name));
        for (kind, name) in upload.into_iter().chain(public) {
            let manifest = Manifest {
                created_at: Utc::now(),
                app_version: "1".into(),
                company: None,
                db_key: Zeroizing::new("00".repeat(32)),
            };
            let out = fs::File::create(&file).unwrap();
            let mut out = format::begin(out, "password", &manifest).unwrap();
            format::write_entry(&mut out, kind, name, 1, &mut &b"x"[..]).unwrap();
            format::finish(out, 1).unwrap();

            let key = Dek::generate().unwrap();
            let rt = tokio::runtime::Runtime::new().unwrap();
            let result = rt.block_on(stage_restore(&dir, &file, "password", &key));
            assert_eq!(result.err().unwrap().code(), "damaged", "{name}");
            assert_eq!(fs::read_dir(&base).unwrap().count(), 2, "{name}");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{name}");
        }
    }
}
