//! Sends the books on this computer to a hosted Konto, as an ordinary backup
//! under a password used only for this.

use konto_backup::Source;
use konto_crypto::Dek;
use std::path::{Path, PathBuf};
use tokio::io::AsyncReadExt;

use crate::backup::Failure;
use crate::cloud::Connection;

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn send(
    data_dir: &Path,
    dek: &Dek,
    connection: &Connection,
    token: &str,
    replace: bool,
) -> Result<serde_json::Value, Failure> {
    let random = || Dek::generate().map(|d| d.to_hex()).map_err(Failure::internal);
    let password = random()?;
    let file = TempFile(std::env::temp_dir().join(format!("konto-{}.{}", random()?, konto_backup::EXTENSION)));
    let public_dir = crate::server::public_dir(data_dir);
    let source = Source {
        data_dir,
        dek,
        public_dir: public_dir.as_deref(),
        app_version: env!("CARGO_PKG_VERSION"),
    };
    // Not a backup people have: the reminder to make one stays as it is.
    let copy = konto_backup::create_copy(&source, &file.0, &password).await?;

    let open = tokio::fs::File::open(&file.0).await.map_err(Failure::internal)?;
    let size = open.metadata().await.map_err(Failure::internal)?.len();
    let parts = futures_util::stream::try_unfold(open, |mut open| async move {
        let mut part = vec![0; 256 * 1024];
        let read = open.read(&mut part).await?;
        part.truncate(read);
        Ok::<_, std::io::Error>((read > 0).then_some((part, open)))
    });
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(Failure::internal)?;
    let answer = http
        .post(format!("{}/cloud/books", connection.url))
        .header("cookie", format!("konto_access={}", connection.access))
        .header("content-length", size)
        .header("x-backup-password", &password)
        .header("x-replace", if replace { "yes" } else { "no" })
        .bearer_auth(token)
        .body(reqwest::Body::wrap_stream(parts))
        .send()
        .await
        .map_err(|e| Failure { code: "offline", detail: e.to_string() })?;
    let status = answer.status();
    let mut body: serde_json::Value = answer.json().await.unwrap_or_default();
    if status.is_success() {
        // Files of a type no longer accepted; people must be told.
        body["skipped"] = serde_json::json!(copy.skipped);
        return Ok(body);
    }
    let code = match body["code"].as_str() {
        Some("not_empty") => "not_empty",
        Some("signed_out") => "signed_out",
        Some("forbidden") => "cloud_forbidden",
        Some("too_new") => "cloud_too_old",
        _ => "internal",
    };
    Err(Failure { code, detail: status.to_string() })
}
