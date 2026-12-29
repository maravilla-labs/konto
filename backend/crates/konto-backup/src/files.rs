use konto_common::paths::plain_relative_path;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::error::{BackupError, Result};

/// Removes a file or directory when dropped, unless kept.
pub(crate) struct Cleanup(Option<PathBuf>);

impl Cleanup {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(Some(path.into()))
    }

    pub fn keep(&mut self) {
        self.0 = None;
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(path) = &self.0
            && let Err(e) = remove(path)
        {
            tracing::warn!("Could not remove {}: {e}", path.display());
        }
    }
}

/// Remove a file or directory tree; a missing one is fine.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) => Err(e),
    };
    match result {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Make renames in `dir` durable (Unix; other systems have no equivalent).
pub(crate) fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// All regular files under `root` as `/`-separated relative paths, sorted.
/// Links are not followed: they could lead out of the directory.
pub(crate) fn list_files(root: &Path) -> Result<Vec<String>> {
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            let rel = format!("{prefix}{}", name.to_string_lossy());
            if kind.is_dir() {
                stack.push((entry.path(), format!("{rel}/")));
            } else if name.to_str().is_some() && plain_relative_path(&rel).is_some() {
                found.push(rel);
            } else {
                // Leaving it out silently would make the backup incomplete.
                let msg = format!("unsupported file name: {}", entry.path().display());
                return Err(BackupError::Io(io::Error::other(msg)));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// File types the upload handlers accept (`konto-api/src/middleware/upload.rs`).
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp"];
const DOCUMENTS: &[&str] = &["pdf", "png", "jpg", "jpeg", "gif", "webp", "xlsx", "csv", "txt"];

/// A path in the public directory, which the server serves as `/uploads`.
pub(crate) enum PublicFile {
    /// Expected place and type.
    Known(PathBuf),
    /// In a place of ours, but not a type a backup may bring back: the directory
    /// is served to browsers, so a page or script must not get in.
    WrongType,
    /// Not written by the server.
    Foreign,
}

/// Classify a path in the public directory. Used when making a backup, when
/// reading one and when writing the files.
pub(crate) fn public_file(raw: &str) -> PublicFile {
    let Some(path) = plain_relative_path(raw) else { return PublicFile::Foreign };
    let types = match raw.split_once('/') {
        None if raw.starts_with("logo.") => IMAGES,
        Some(("avatars", name)) if !name.contains('/') => IMAGES,
        Some(("receipts", name)) if !name.contains('/') => DOCUMENTS,
        _ => return PublicFile::Foreign,
    };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if types.contains(&ext.as_str()) { PublicFile::Known(path) } else { PublicFile::WrongType }
}

/// Fail if `root` or any existing part of `rel` below it is a symbolic link.
pub(crate) fn refuse_links(root: &Path, rel: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    let mut parts = rel.components();
    loop {
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            let msg = format!("{} is a symbolic link", path.display());
            return Err(BackupError::Io(io::Error::other(msg)));
        }
        match parts.next() {
            Some(part) => path.push(part),
            None => return Ok(()),
        }
    }
}

/// Write `rel` below `root` without going through a symbolic link, neither in
/// the directories nor at the file itself.
pub(crate) fn write_below(root: &Path, rel: &Path, data: &[u8]) -> Result<()> {
    refuse_links(root, rel)?;
    let target = root.join(rel);
    fs::create_dir_all(target.parent().unwrap_or(root))?;
    // A new file renamed over the target replaces whatever is there.
    let mut tmp = target.as_os_str().to_os_string();
    tmp.push(".restore-tmp");
    let tmp = PathBuf::from(tmp);
    remove(&tmp)?;
    let mut cleanup = Cleanup::new(&tmp);
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, &target)?;
    cleanup.keep();
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn public_files_are_limited_to_known_places_and_types() {
        for good in ["logo.png", "avatars/u1.JPG", "receipts/r.pdf"] {
            assert!(matches!(public_file(good), PublicFile::Known(_)), "{good}");
        }
        for bad in ["logo.html", "logo.svg", "logo.", "avatars/u1.pdf", "receipts/r.html", "receipts/r"] {
            assert!(matches!(public_file(bad), PublicFile::WrongType), "{bad}");
        }
        for foreign in ["index.html", "x.png", "avatars/a/b.png", "avatars/../x.png", "/logo.png", "other/x.png"] {
            assert!(matches!(public_file(foreign), PublicFile::Foreign), "{foreign}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_written_through_a_link() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("konto-links-{}", std::process::id()));
        let _base = Cleanup::new(&base);
        let (root, outside) = (base.join("root"), base.join("outside"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("logo.png"), "safe").unwrap();
        symlink(outside.join("logo.png"), root.join("logo.png")).unwrap();
        symlink(&outside, root.join("avatars")).unwrap();
        symlink(&outside, base.join("linked-root")).unwrap();

        assert!(write_below(&root, Path::new("logo.png"), b"evil").is_err());
        assert!(write_below(&root, Path::new("avatars/a.png"), b"evil").is_err());
        assert!(write_below(&base.join("linked-root"), Path::new("new.png"), b"evil").is_err());
        assert_eq!(fs::read(outside.join("logo.png")).unwrap(), b"safe");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);

        write_below(&root, Path::new("receipts/r.pdf"), b"one").unwrap();
        write_below(&root, Path::new("receipts/r.pdf"), b"two").unwrap();
        assert_eq!(fs::read(root.join("receipts/r.pdf")).unwrap(), b"two");
        assert_eq!(fs::read_dir(root.join("receipts")).unwrap().count(), 1);
    }
}
