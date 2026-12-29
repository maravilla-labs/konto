//! Reads a file an assistant names, in the assistant's own process. Text in a
//! document could talk the assistant into naming a private file, so only
//! documents are read, recognised by their content, and never from folders
//! where programs keep keys and settings.

use konto_assistant::file::{self, File, LARGEST, kind};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// `path` or `content_base64` of the arguments; `None` if neither is given.
pub fn read(arguments: &serde_json::Value, konto: &Path) -> Result<Option<File>, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if let Some(path) = arguments["path"].as_str() {
        let (path, data) = open(Path::new(path), konto)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        return Ok(Some(File { from: path.to_string_lossy().into_owned(), name, data: STANDARD.encode(data) }));
    }
    file::given(arguments)
}

/// Windows reads both slashes the same. Also covers `\\?\UNC\`.
fn is_network(path: &Path) -> bool {
    path.to_string_lossy().replace('/', r"\").starts_with(r"\\")
}

fn open(asked: &Path, konto: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    // On Windows even looking at a network path sends the user's sign-in there.
    if !asked.is_absolute() || is_network(asked) {
        return Err("Give the full path of a file on this computer.".into());
    }
    let refused = |path: &Path| format!("{} is in a place Konto takes no files from. The user can choose it in Konto instead: \
                                         call again without a path.", path.display());
    let missing = |_| format!("{} cannot be read.", asked.display());
    // Also follows links, so what counts is where the file really is.
    let path = std::fs::canonicalize(asked).map_err(missing)?;
    if private(asked) || private(&path) || std::fs::canonicalize(konto).is_ok_and(|konto| path.starts_with(konto)) {
        return Err(refused(&path));
    }
    // Before opening: opening a pipe would wait for ever.
    if !std::fs::metadata(&path).map_err(missing)?.is_file() {
        return Err(format!("{} is not a file.", path.display()));
    }
    let mut data = Vec::new();
    let file = std::fs::File::open(&path).map_err(missing)?;
    file.take(LARGEST as u64 + 1).read_to_end(&mut data).map_err(missing)?;
    if data.len() > LARGEST {
        return Err(format!("{} is larger than 10 MB.", path.display()));
    }
    kind(&path.to_string_lossy(), &data)?;
    Ok((path, data))
}

/// Hidden folders and those of the system and of programs.
fn private(path: &Path) -> bool {
    let names: Vec<String> = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
        _ => None,
    }).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let synced = names.windows(2).any(|w| matches!(w, ["library", "mobile documents" | "cloudstorage"]));
    names.iter().any(|name| name.starts_with('.'))
        || matches!(names[..], ["private", "etc", ..])
        || matches!(names[..], ["etc" | "proc" | "sys" | "dev" | "root" | "system" | "windows" | "programdata", ..])
        || names.contains(&"appdata")
        || (names.contains(&"library") && !synced)
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod tests;
