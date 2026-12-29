//! Reads a file an assistant names, in the assistant's own process. Text in a
//! document could talk the assistant into naming a private file, so only
//! documents are read, recognised by their content, and never from folders
//! where programs keep keys and settings.

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The limit of the server.
pub const LARGEST: usize = 10 * 1024 * 1024;
/// More than this a model cannot pass on reliably.
const LARGEST_CONTENT: usize = 200 * 1024;

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[derive(Serialize, Deserialize)]
pub struct File {
    /// The full path, or where else it comes from.
    pub from: String,
    pub name: String,
    /// Base64.
    pub data: String,
}

/// `path` or `content_base64` of the arguments; `None` if neither is given.
pub fn read(arguments: &serde_json::Value, konto: &Path) -> Result<Option<File>, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if let Some(path) = arguments["path"].as_str() {
        let (path, data) = open(Path::new(path), konto)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        return Ok(Some(File { from: path.to_string_lossy().into_owned(), name, data: STANDARD.encode(data) }));
    }
    let Some(content) = arguments["content_base64"].as_str() else { return Ok(None) };
    let name = arguments["file_name"].as_str().ok_or("Give file_name with content_base64.")?;
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return Err("file_name must be a plain name.".into());
    }
    if content.len() > LARGEST_CONTENT * 4 / 3 {
        return Err("Too large for content_base64. Give the path, or neither to let the user choose the file in Konto.".into());
    }
    let data = STANDARD.decode(content).map_err(|_| "content_base64 is not valid.")?;
    kind(name, &data)?;
    Ok(Some(File { from: "content given by the assistant".into(), name: name.into(), data: content.into() }))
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

/// The type of a document. Its content must be what its name says.
pub fn kind(name: &str, data: &[u8]) -> Result<&'static str, String> {
    let extension = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let (kind, fits) = match extension.as_str() {
        "pdf" => ("application/pdf", data.starts_with(b"%PDF-")),
        "png" => ("image/png", data.starts_with(b"\x89PNG\r\n\x1a\n")),
        "jpg" | "jpeg" => ("image/jpeg", data.starts_with(b"\xFF\xD8\xFF")),
        "gif" => ("image/gif", data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")),
        "webp" => ("image/webp", data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")),
        "xlsx" => (XLSX, data.starts_with(b"PK\x03\x04") && data.windows(12).any(|w| w == b"xl/workbook.")),
        // The bank statement format all Swiss and German banks offer.
        "xml" => ("application/xml", data[..data.len().min(4096)].windows(8).any(|w| w == b"camt.053")),
        _ => return Err("Only PDF, PNG, JPEG, GIF, WebP and XLSX files can be attached, and camt.053 XML files imported. \
                         The user can attach text files in Konto itself.".into()),
    };
    if fits { Ok(kind) } else { Err(format!("The content of {name} is not what its name says.")) }
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod tests;
