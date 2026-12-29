//! The logo and avatars. They live in `uploads` of the working directory and
//! are encrypted there once the program has a key.

use konto_crypto::{aead, Dek};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

pub const DIR: &str = "uploads";
const PLACES: [&str; 3] = ["", "avatars", "receipts"];

static KEY: RwLock<Option<Dek>> = RwLock::new(None);

/// Encrypt from now on, and what is already there. A file that cannot be
/// encrypted stays readable.
pub fn use_key(dek: &Dek) {
    *KEY.write().unwrap_or_else(PoisonError::into_inner) = Some(dek.clone());
    for place in PLACES {
        if let Err(e) = seal_existing(&Path::new(DIR).join(place), dek) {
            tracing::error!("Could not encrypt the files in {DIR}/{place}: {e}");
        }
    }
}

fn key() -> Option<Dek> {
    KEY.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// `name` is `logo.<type>` or `avatars/<file>`.
pub fn write(name: &str, data: &[u8]) -> Result<()> {
    let path = Path::new(DIR).join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match key() {
        Some(dek) => replace(&path, &seal(&dek, data)?),
        None => replace(&path, data),
    }
}

/// Links are not followed. What does not open with the key is a file from
/// before it was encrypted.
pub fn read(path: &Path) -> Result<Vec<u8>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(ErrorKind::NotFound.into());
    }
    let blob = std::fs::read(path)?;
    Ok(key().and_then(|dek| aead::open(dek.as_bytes(), &blob).ok()).unwrap_or(blob))
}

fn seal(dek: &Dek, data: &[u8]) -> Result<Vec<u8>> {
    aead::seal(dek.as_bytes(), data).map_err(|e| Error::other(e.to_string()))
}

fn replace(path: &Path, data: &[u8]) -> Result<()> {
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".new");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, data)?;
    std::fs::rename(&temp, path)
}

/// The working directory may hold files that are not ours, so only the places
/// and names this program uses are touched.
fn seal_existing(dir: &Path, dek: &Dek) -> Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let logo = entry.file_name().to_string_lossy().starts_with("logo.");
        if !entry.file_type()?.is_file() || (dir == Path::new(DIR).join("") && !logo) {
            continue;
        }
        let data = std::fs::read(entry.path())?;
        if aead::open(dek.as_bytes(), &data).is_err() {
            replace(&entry.path(), &seal(dek, &data)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn existing_files_are_encrypted_once_and_stay_readable() {
        let dir = std::env::temp_dir().join(format!("konto-public-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("u1.png");
        std::fs::write(&file, b"face").unwrap();
        let dek = Dek::from_bytes([3; 32]);
        seal_existing(&dir, &dek).unwrap();
        let sealed = std::fs::read(&file).unwrap();
        assert_eq!(aead::open(dek.as_bytes(), &sealed).unwrap(), b"face");
        seal_existing(&dir, &dek).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), sealed);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
