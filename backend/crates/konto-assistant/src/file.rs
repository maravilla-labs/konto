//! Files an assistant hands over. Only documents, recognised by their content.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The limit of the server.
pub const LARGEST: usize = 10 * 1024 * 1024;
/// More than this a model cannot pass on reliably.
pub const LARGEST_CONTENT: usize = 200 * 1024;

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[derive(Serialize, Deserialize)]
pub struct File {
    /// The full path, or where else it comes from.
    pub from: String,
    pub name: String,
    /// Base64.
    pub data: String,
}

/// The content given in the arguments; `None` if there is none.
pub fn given(arguments: &Value) -> Result<Option<File>, String> {
    let Some(content) = arguments["content_base64"].as_str() else { return Ok(None) };
    let name = arguments["file_name"].as_str().ok_or("Give file_name with content_base64.")?;
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return Err("file_name must be a plain name.".into());
    }
    if content.len() > LARGEST_CONTENT * 4 / 3 {
        return Err("Too large for content_base64. The user can add the file in Konto.".into());
    }
    let data = STANDARD.decode(content).map_err(|_| "content_base64 is not valid.")?;
    kind(name, &data)?;
    Ok(Some(File { from: "content given by the assistant".into(), name: name.into(), data: content.into() }))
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
