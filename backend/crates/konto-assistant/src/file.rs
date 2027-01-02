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
    if let Some(xml) = arguments["xml"].as_str() {
        if xml.len() > LARGEST_CONTENT {
            return Err("Too large for xml. The user can add the file in Konto, see open_in_konto.".into());
        }
        let name = "statement.xml";
        kind(name, xml.as_bytes())?;
        return Ok(Some(File { from: "text given by the assistant".into(), name: name.into(), data: STANDARD.encode(xml) }));
    }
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
        // Photos of an iPhone. They can be kept, but not looked at here.
        "heic" => ("image/heic", data.get(4..8) == Some(b"ftyp")),
        "xlsx" => (XLSX, data.starts_with(b"PK\x03\x04") && data.windows(12).any(|w| w == b"xl/workbook.")),
        // The bank statement format all Swiss and German banks offer.
        "xml" => ("application/xml", data[..data.len().min(4096)].windows(8).any(|w| w == b"camt.053")),
        // Several statements in one file; the server looks inside.
        "zip" => ("application/zip", data.starts_with(b"PK\x03\x04")),
        _ => return Err("Only PDF, PNG, JPEG, GIF, WebP, HEIC and XLSX files can be attached, and camt.053 files (XML or ZIP) imported. \
                         The user can attach text files in Konto itself.".into()),
    };
    if fits { Ok(kind) } else { Err(format!("The content of {name} is not what its name says.")) }
}

/// A name for a file that came without one that says what it is.
pub fn named(name: &str, data: &[u8]) -> Result<String, String> {
    let plain: String = name.rsplit(['/', '\\']).next().unwrap_or_default().trim_start_matches('.').chars().take(120).collect();
    if kind(&plain, data).is_ok() {
        return Ok(plain);
    }
    ["pdf", "png", "jpg", "gif", "webp", "heic", "xlsx", "xml", "zip"].iter().map(|ending| format!("file.{ending}"))
        .find(|name| kind(name, data).is_ok())
        .ok_or_else(|| "This is not a file Konto takes: PDF, PNG, JPEG, GIF, WebP, XLSX, or a camt.053 statement.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_content_decides_what_a_file_is() {
        assert_eq!(named("../a/Rechnung Müller.pdf", b"%PDF-1.7").unwrap(), "Rechnung Müller.pdf");
        assert_eq!(named("download", b"%PDF-1.7").unwrap(), "file.pdf");
        assert_eq!(named("x.pdf", b"<Document xmlns=\"urn:camt.053.001.08\">").unwrap(), "file.xml");
        assert!(named("x.pdf", b"MZ").is_err());
    }
}
