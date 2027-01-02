//! Files from a chat. The assistant's app gives an address where the file can be
//! fetched for a short time. The address comes from outside, so it may only lead
//! to the internet, never into the own network.

use std::net::SocketAddr;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use konto_assistant::file::{File, LARGEST, named};
use konto_core::services::mail_host::public_address;
use reqwest::{Client, Url};
use serde_json::Value;

const LIMIT: Duration = Duration::from_secs(30);

const FAILED: &str = "The file could not be fetched from the chat. The user can add it again, or in Konto: open_in_konto shows where.";

/// The file behind the argument `file` of a tool.
pub async fn fetch(given: &Value) -> Result<File, String> {
    let url = given["download_url"].as_str().ok_or("file needs download_url and file_id, as your app gives them.")?;
    let url = Url::parse(url).map_err(|_| FAILED)?;
    let host = url.host_str().unwrap_or_default().to_string();
    let plain = url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none();
    if !plain || host.is_empty() {
        return Err("A file can only be fetched from an https address.".into());
    }
    let address = public_address(host.trim_matches(['[', ']']), 443).await.ok_or(FAILED)?;
    // The address that was checked is the one that is used, whatever the name says later.
    let client = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
        .resolve(&host, SocketAddr::new(address, 443)).https_only(true).timeout(LIMIT);
    let data = load(&client.build().map_err(|_| FAILED)?, url.clone(), LARGEST).await?;
    let name = given["file_name"].as_str().or_else(|| url.path_segments()?.next_back()).unwrap_or_default();
    Ok(File { from: "file from the chat".into(), name: named(name, &data)?, data: STANDARD.encode(data) })
}

async fn load(client: &Client, url: Url, largest: usize) -> Result<Vec<u8>, String> {
    let mut answer = client.get(url).send().await.map_err(|_| FAILED)?;
    if !answer.status().is_success() {
        return Err(FAILED.into());
    }
    let mut data = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(|_| FAILED)? {
        if data.len() + part.len() > largest {
            return Err("The file is larger than 10 MB.".into());
        }
        data.extend_from_slice(&part);
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::response::Redirect;
    use axum::routing::get;
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn addresses_into_the_own_network_are_refused() {
        for url in [
            "http://example.com/a.pdf", "https://127.0.0.1/a.pdf", "https://localhost/a.pdf", "https://[::1]/a.pdf",
            "https://10.0.0.1/a", "https://169.254.169.254/latest/meta-data", "https://192.168.1.1/", "https://example.com:8443/a",
            "https://user:secret@example.com/a", "file:///etc/hosts", "https://2130706433/a", "",
        ] {
            assert!(fetch(&json!({ "download_url": url, "file_id": "f" })).await.is_err(), "{url}");
        }
        assert!(fetch(&json!({ "file_id": "f" })).await.is_err());
    }

    #[tokio::test]
    async fn redirects_and_large_files_are_refused() {
        let app = Router::new()
            .route("/small", get(|| async { "12345" }))
            .route("/away", get(|| async { Redirect::temporary("/small") }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let at = |path: &str| Url::parse(&format!("http://127.0.0.1:{port}{path}")).unwrap();
        assert_eq!(load(&client, at("/small"), 5).await.unwrap(), b"12345");
        assert!(load(&client, at("/small"), 4).await.is_err());
        assert!(load(&client, at("/away"), 5).await.is_err());
        assert!(load(&client, at("/missing"), 5).await.is_err());
    }
}
