//! Files of the books: attached for an assistant, listed and read back. Adding
//! a file and sending something are always separate steps.

use base64::{Engine, engine::general_purpose::STANDARD};
use konto_core::services::pdf_common;
use reqwest::Method;
use serde_json::{Value, json};

use super::act::fill;
use super::api::{Books, Done, SILENT, picture};
use super::catalogue;
use super::run::text;
use super::tools::FILES;
use super::file::{self, File};

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];
const DOCUMENTS: &[&str] = &["pdf", "png", "jpg", "jpeg", "gif", "webp", "heic", "xlsx", "csv", "txt"];
/// Pages of a PDF to look at, as for the preview of an invoice.
const PAGES: usize = 3;
const LONGEST_TEXT: usize = 40_000;

pub struct Original {
    name: String,
    kind: String,
    data: Vec<u8>,
}

/// The exact name if there is one, else the plain one.
fn file_name(disposition: &str) -> String {
    let exact = disposition.split_once("filename*=UTF-8''").map(|(_, name)| {
        let name = name.split(';').next().unwrap_or_default();
        percent_encoding::percent_decode_str(name).decode_utf8_lossy().into_owned()
    });
    let plain = || disposition.split_once("filename=").map_or("file", |(_, name)| name).split(';').next().unwrap_or_default();
    exact.unwrap_or_else(|| plain().trim_matches('"').to_string())
}

impl Original {
    pub async fn read(answer: reqwest::Response) -> Result<Self, String> {
        let header = |name: &str| {
            answer.headers().get(name).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).unwrap_or_default()
        };
        let (kind, disposition) = (header("content-type"), header("content-disposition"));
        let name = file_name(&disposition);
        let data = answer.bytes().await.map_err(|_| SILENT)?.to_vec();
        Ok(Self { name, kind, data })
    }

    /// As something to look at, and where the original is. One that was made by
    /// this very step cannot be fetched again and comes in full.
    pub async fn shown(self, link: Option<String>) -> Done {
        let Self { name, kind, data } = self;
        let mut about = json!({ "file_name": name, "type": kind, "size": data.len() });
        let mut parts = vec![];
        let Some(uri) = link else {
            about["note"] = json!("The whole file is attached below. Save it unchanged for the user.");
            let text = String::from_utf8_lossy(&data);
            let file = json!({ "uri": format!("{FILES}made/{name}"), "mimeType": kind, "text": text });
            parts.push(json!({ "type": "resource", "resource": file }));
            return Done { data: about, parts };
        };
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
        parts.push(json!({ "type": "resource_link", "uri": uri, "name": name, "mimeType": kind }));
        Done { data: about, parts }
    }
}

/// The type of a file. Only the user may choose plain text, which can be
/// anything, a password list too.
fn kind(file: &File, chosen: bool, data: &[u8]) -> Result<&'static str, String> {
    let name = file.name.to_lowercase();
    match name.rsplit_once('.') {
        Some((_, "csv")) if chosen => Ok("text/csv"),
        Some((_, "txt")) if chosen => Ok("text/plain"),
        _ => file::kind(&file.name, data),
    }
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

    pub async fn send_file(&self, path: &str, file: &File, chosen: bool, statement: bool) -> Result<Value, String> {
        let data = STANDARD.decode(&file.data).map_err(|_| "The file did not arrive.")?;
        let kind = kind(file, chosen, &data)?;
        if matches!(kind, "application/xml" | "application/zip") != statement {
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
            None => self.desk.choose(&name, DOCUMENTS).await?,
        };
        let added = self.send_file(&path, &file, chosen, false).await?;
        let data = json!({
            "attached": { "file": file.from, "file_id": added["id"], "file_name": added["file_name"], "size": added["file_size"] },
            "to": { "target": given["target"], "id": given["target_id"], "name": name },
        });
        Ok(Done { data, ..Done::default() })
    }

    pub async fn import_statement(&self, given: &Value, file: Option<File>) -> Result<Done, String> {
        let file = match file {
            Some(file) => file,
            None => self.desk.choose("bank statement", &["xml", "zip"]).await?,
        };
        let path = match given["bank_account_id"].as_str() {
            Some(_) => fill("/bank-transactions/import/{bank_account_id}", given)?,
            None => "/bank-transactions/import".into(),
        };
        let mut result = self.send_file(&path, &file, false, true).await?;
        for statement in result["statements"].as_array_mut().into_iter().flatten() {
            let checked = !statement["opening_balance"].is_null() && !statement["closing_balance"].is_null();
            statement["balances"] = json!(if checked {
                "checked: opening balance and transactions give the closing balance"
            } else {
                "not in the file, so nobody can tell whether it is complete"
            });
        }
        let next = "Nothing is booked yet. Go on with bank_suggestions for this account, also if everything was known already.";
        let data = json!({ "imported_from": file.from, "imported_count": result["imported_count"],
                           "already_known": result["skipped_count"], "statements": result["statements"], "next": next });
        Ok(Done { data, ..Done::default() })
    }

    pub async fn picture(&self, given: &Value, file: Option<File>) -> Result<Done, String> {
        let (path, purpose) = match given["target"].as_str() {
            Some("company_logo") => ("/settings/logo", &self.company),
            _ => ("/auth/me/avatar", &self.user),
        };
        let file = match file {
            Some(file) => file,
            None => self.desk.choose(purpose, PICTURES).await?,
        };
        if !PICTURES.contains(&file.name.rsplit('.').next().unwrap_or_default().to_lowercase().as_str()) {
            return Err("Only PNG, JPEG, GIF and WebP pictures.".into());
        }
        self.send_file(path, &file, false, false).await?;
        Ok(Done { data: json!({ "uploaded": file.from, "as": given["target"] }), ..Done::default() })
    }

    pub async fn files(&self, given: &Value) -> Result<Done, String> {
        let (name, path) = self.target(given).await?;
        let mut data = json!({ "of": name, "files": self.get(&path, &[]).await? });
        // The receipt of a booking is usually with its expense.
        if given["target"] == "journal_entry" {
            let entry = self.get(&format!("/journal/{}", text(&given["target_id"])), &[]).await?;
            let mut elsewhere = vec![];
            for from in entry["belongs_to"].as_array().into_iter().flatten() {
                let mut from = from.clone();
                if from["kind"] == "expense" {
                    from["files"] = self.get(&format!("/expenses/{}/receipts", text(&from["id"])), &[]).await.unwrap_or_default();
                    from["read_with"] = json!("read_file, target expense");
                } else if from["kind"] == "invoice" {
                    from["read_with"] = json!("read_file, target invoice, with this id as file_id");
                }
                elsewhere.push(from);
            }
            data["belongs_to"] = json!(elsewhere);
        }
        Ok(Done { data, ..Done::default() })
    }

    async fn download(&self, given: &Value) -> Result<Original, String> {
        let id = text(&given["file_id"]);
        let made = given["target"].as_str().and_then(catalogue::file);
        let path = match given["target"].as_str() {
            _ if made.is_some() => fill(made.map_or("", |action| &action.path), &catalogue::ids(made, &id))?,
            Some("invoice") => format!("/invoices/{id}/pdf"),
            Some("expense") => format!("/expenses/receipts/{id}/download"),
            Some("journal_entry") => format!("/journal/attachments/{id}/download"),
            _ => format!("/project-files/{id}/download"),
        };
        let answer = self.start(Method::GET, &path).send().await.map_err(|_| SILENT)?;
        Original::read(self.accepted(answer).await?).await
    }

    /// The unchanged file, as the content of a resource.
    pub async fn original(&self, given: &Value) -> Result<Value, String> {
        let file = self.download(given).await?;
        Ok(json!({ "mimeType": file.kind, "blob": STANDARD.encode(file.data) }))
    }

    pub async fn read_file(&self, given: &Value) -> Result<Done, String> {
        let uri = format!("{FILES}{}/{}", text(&given["target"]), text(&given["file_id"]));
        Ok(self.download(given).await?.shown(Some(uri)).await)
    }
}
