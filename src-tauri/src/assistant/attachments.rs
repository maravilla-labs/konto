//! Files of the books: attached for an assistant, listed and read back. Adding
//! a file and sending something are always separate steps.

use base64::{Engine, engine::general_purpose::STANDARD};
use konto_core::services::pdf_common;
use reqwest::Method;
use serde_json::{Value, json};

use super::api::{Books, Done, SILENT, picture};
use super::pages;
use super::run::text;
use super::tools::FILES;
use super::upload::{self, File};

const DOCUMENTS: &[&str] = &["pdf", "png", "jpg", "jpeg", "gif", "webp", "xlsx", "csv", "txt"];
/// Pages of a PDF to look at, as for the preview of an invoice.
const PAGES: usize = 3;
const LONGEST_TEXT: usize = 40_000;

struct Original {
    name: String,
    kind: String,
    data: Vec<u8>,
}

/// The type of a file. Only the user may choose plain text, which can be
/// anything, a password list too.
fn kind(file: &File, chosen: bool, data: &[u8]) -> Result<&'static str, String> {
    let name = file.name.to_lowercase();
    match name.rsplit_once('.') {
        Some((_, "csv")) if chosen => Ok("text/csv"),
        Some((_, "txt")) if chosen => Ok("text/plain"),
        _ => upload::kind(&file.name, data),
    }
}

async fn choose(purpose: &str, endings: &[&str]) -> Result<File, String> {
    let path = pages::choose_file(purpose, endings).await?;
    let about = |e: std::io::Error| format!("{} cannot be read: {e}", path.display());
    if std::fs::metadata(&path).map_err(about)?.len() > upload::LARGEST as u64 {
        return Err(format!("{} is larger than 10 MB.", path.display()));
    }
    let data = STANDARD.encode(std::fs::read(&path).map_err(about)?);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(File { from: path.to_string_lossy().into_owned(), name, data })
}

impl Books {
    /// Name of what a file belongs to, and where its files are.
    async fn target(&self, given: &Value) -> Result<(String, String), String> {
        let id = text(&given["target_id"]);
        let (record, files) = match given["target"].as_str() {
            Some("expense") => (format!("/expenses/{id}"), "receipts"),
            Some("journal_entry") => (format!("/journal/{id}"), "attachments"),
            _ => (format!("/projects/{id}"), "files"),
        };
        let found = self.get(&record, &[]).await?;
        let name = found["name"].as_str().or(found["description"].as_str()).or(found["entry"]["description"].as_str());
        Ok((name.unwrap_or(&id).to_string(), format!("{record}/{files}")))
    }

    async fn send_file(&self, path: &str, file: &File, chosen: bool, statement: bool) -> Result<Value, String> {
        let data = STANDARD.decode(&file.data).map_err(|_| "The file did not arrive.")?;
        let kind = kind(file, chosen, &data)?;
        if (kind == "application/xml") != statement {
            return Err("This kind of file does not belong here.".into());
        }
        let part = reqwest::multipart::Part::bytes(data).file_name(file.name.clone());
        let part = part.mime_str(kind).map_err(|e| e.to_string())?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let answer = self.start(Method::POST, path).multipart(form).send().await.map_err(|_| SILENT)?;
        Ok(self.accepted(answer).await?.json().await.unwrap_or_default())
    }

    pub async fn attach(&self, given: &Value, file: Option<File>) -> Result<Done, String> {
        let (name, path) = self.target(given).await?;
        let chosen = file.is_none();
        let file = match file {
            Some(file) => file,
            None => choose(&name, DOCUMENTS).await?,
        };
        let added = self.send_file(&path, &file, chosen, false).await?;
        let data = json!({
            "attached": { "file": file.from, "file_id": added["id"], "file_name": added["file_name"], "size": added["file_size"] },
            "to": { "target": given["target"], "id": given["target_id"], "name": name },
        });
        Ok(Done { data, ..Done::default() })
    }

    pub async fn import_statement(&self, given: &Value, file: Option<File>) -> Result<Done, String> {
        let id = text(&given["bank_account_id"]);
        let accounts = self.get("/bank-accounts", &[]).await?;
        let list = accounts.as_array().or(accounts["data"].as_array());
        let account = list.and_then(|list| list.iter().find(|a| a["id"] == id.as_str()));
        let name = account.map(|a| text(&a["name"])).ok_or("There is no such bank account.")?;
        let chosen = file.is_none();
        let file = match file {
            Some(file) => file,
            None => choose(&name, &["xml"]).await?,
        };
        let result = self.send_file(&format!("/bank-transactions/import/{id}"), &file, chosen, true).await?;
        let data = json!({ "imported_from": file.from, "into": { "id": id, "name": name }, "result": result });
        Ok(Done { data, ..Done::default() })
    }

    pub async fn files(&self, given: &Value) -> Result<Done, String> {
        let (name, path) = self.target(given).await?;
        let data = json!({ "of": name, "files": self.get(&path, &[]).await? });
        Ok(Done { data, ..Done::default() })
    }

    async fn download(&self, given: &Value) -> Result<Original, String> {
        let id = text(&given["file_id"]);
        let path = match given["target"].as_str() {
            Some("invoice") => format!("/invoices/{id}/pdf"),
            Some("expense") => format!("/expenses/receipts/{id}/download"),
            Some("journal_entry") => format!("/journal/attachments/{id}/download"),
            _ => format!("/project-files/{id}/download"),
        };
        let answer = self.start(Method::GET, &path).send().await.map_err(|_| SILENT)?;
        let answer = self.accepted(answer).await?;
        let header = |name: &str| {
            answer.headers().get(name).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).unwrap_or_default()
        };
        let (kind, disposition) = (header("content-type"), header("content-disposition"));
        let name = disposition.split_once("filename=").map_or("file", |(_, name)| name).trim_matches('"').to_string();
        let data = answer.bytes().await.map_err(|_| SILENT)?.to_vec();
        Ok(Original { name, kind, data })
    }

    /// The unchanged file, as the content of a resource.
    pub async fn original(&self, given: &Value) -> Result<Value, String> {
        let file = self.download(given).await?;
        Ok(json!({ "mimeType": file.kind, "blob": STANDARD.encode(file.data) }))
    }

    pub async fn read_file(&self, given: &Value) -> Result<Done, String> {
        let Original { name, kind, data } = self.download(given).await?;
        let mut about = json!({ "file_name": name, "type": kind, "size": data.len() });
        let mut parts = vec![];
        if kind.starts_with("image/") {
            parts.push(picture(&kind, &json!(STANDARD.encode(&data))));
        } else if kind.starts_with("text/") {
            about["text"] = json!(String::from_utf8_lossy(&data).chars().take(LONGEST_TEXT).collect::<String>());
        } else if kind == "application/pdf" {
            // A broken file must not stop the app.
            let drawn = tokio::task::spawn_blocking(move || pdf_common::pdf_pictures(&data, PAGES)).await;
            let pages = drawn.ok().and_then(Result::ok).unwrap_or_default();
            about["pages_shown"] = json!(pages.len());
            parts.extend(pages.iter().map(|page| picture("image/png", &json!(STANDARD.encode(page)))));
        }
        let uri = format!("{FILES}{}/{}", text(&given["target"]), text(&given["file_id"]));
        parts.push(json!({ "type": "resource_link", "uri": uri, "name": name, "mimeType": kind }));
        Ok(Done { data: about, parts })
    }
}
