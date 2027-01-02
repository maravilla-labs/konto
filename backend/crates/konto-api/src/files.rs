//! Names and types of files that people add and get back.
use axum::extract::Multipart;
use konto_common::error::AppError;

use crate::middleware::upload::validate_document;

/// A checked file from an upload.
pub struct Uploaded {
    pub name: String,
    pub mime: &'static str,
    pub data: Vec<u8>,
}

/// The first file of a form.
pub async fn uploaded(form: &mut Multipart) -> Result<Uploaded, AppError> {
    let invalid = |e: axum::extract::multipart::MultipartError| AppError::Validation(format!("Invalid upload: {e}"));
    let field = form.next_field().await.map_err(invalid)?
        .ok_or_else(|| AppError::Validation("No file provided".into()))?;
    let name = clean_name(field.file_name().unwrap_or_default());
    let data = field.bytes().await.map_err(invalid)?.to_vec();
    let mime = validate_document(&name, &data)?;
    Ok(Uploaded { name, mime, data })
}

/// Only the last part of a path, without what cannot be shown.
pub fn clean_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    if name.trim().is_empty() { "file".into() } else { name.trim().into() }
}

/// The header that names a file. Umlauts and quotes survive in `filename*`,
/// older programs take the plain name.
pub fn disposition(how: &str, name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() && !"\"\\%".contains(c) { c } else { '_' }).collect();
    let exact: String = name.bytes().map(|b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }
    }).collect();
    format!("{how}; filename=\"{plain}\"; filename*=UTF-8''{exact}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_survive() {
        assert_eq!(clean_name("C:\\Belege\\Zug \"Bern\".pdf"), "Zug \"Bern\".pdf");
        assert_eq!(clean_name("../../\n"), "file");
        assert_eq!(disposition("inline", "Zug \"ü\".pdf"), "inline; filename=\"Zug ____.pdf\"; filename*=UTF-8''Zug%20%22%C3%BC%22.pdf".replace("____", "___"));
    }
}
