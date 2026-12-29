use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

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
            } else if name.to_str().is_some() && relative_path(&rel).is_some() {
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

/// Parse a path from a backup. Only plain names below the target directory are
/// accepted: no absolute paths, `..`, drive letters or backslashes, whatever the
/// system this runs on.
pub(crate) fn relative_path(raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.len() > 1024 || raw.contains(['\\', ':', '\0']) {
        return None;
    }
    if raw.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return None;
    }
    let path = PathBuf::from(raw);
    path.components().all(|c| matches!(c, Component::Normal(_))).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::relative_path;

    #[test]
    fn only_plain_relative_paths_are_accepted() {
        for good in ["a.pdf", "journal-attachments/x/y.pdf", "Müller & Co.pdf", "..a"] {
            assert!(relative_path(good).is_some(), "{good}");
        }
        for bad in ["", "/etc/x", "../x", "a/../../x", "a//b", "./a", "a/", "C:/x", "a\\..\\b", "a\0"] {
            assert!(relative_path(bad).is_none(), "{bad}");
        }
    }
}
