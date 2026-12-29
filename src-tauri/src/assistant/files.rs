//! Files other programs of this computer account read too: written whole or not
//! at all, and readable by the owner only.

use std::io::Write;
use std::path::{Path, PathBuf};

pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Replaces the file in one step. Its permissions stay; a new file is private.
pub fn write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    // People keep such files elsewhere and link to them; the link must stay.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{:08x}.tmp", rand::random::<u32>()));
    let temp: PathBuf = path.with_file_name(name);
    let done = put(&temp, &path, content);
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

fn put(temp: &Path, path: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(temp)?;
    file.write_all(content)?;
    file.sync_all()?;
    if let Ok(former) = std::fs::metadata(path) {
        std::fs::set_permissions(temp, former.permissions())?;
    }
    std::fs::rename(temp, path)
}
