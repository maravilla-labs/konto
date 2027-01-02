//! A Konto that its host made read-only. In a process of its own, because the
//! switch holds for the whole process.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

#[path = "roles/harness.rs"]
mod harness;

use std::collections::{BTreeMap, BTreeSet};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use harness::{app_on, run, App, ADMIN};
use konto_core::services::user_service::UserService;
use konto_server::access::{make_read_only, READ_ONLY_POSTS};
use konto_server::startup::{build_app, serve};
use sea_orm::{ConnectionTrait, DatabaseConnection, Statement};
use serde_json::{json, Value};
use tower::ServiceExt;

const ASSISTANTS: &str = "/api/v1/mcp";
const REVOKE: &str = "/api/v1/api-keys/{id}";

/// Every path there is, with and without sign-in.
fn routes() -> BTreeSet<&'static str> {
    let sources = [include_str!("../src/router.rs"), include_str!("../src/uploads.rs")];
    let after = sources.iter().flat_map(|s| s.split(".route(").skip(1));
    after.filter_map(|s| s.split('"').nth(1)).collect()
}

async fn status(app: &App, token: &str, method: Method, path: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let answer = app.router.clone().oneshot(request).await.unwrap();
    let status = answer.status();
    let body = axum::body::to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

async fn text(db: &DatabaseConnection, sql: String) -> Vec<String> {
    let query = Statement::from_string(db.get_database_backend(), sql);
    let rows = db.query_all(query).await.unwrap();
    rows.iter().map(|r| r.try_get::<Option<String>>("", "v").unwrap().unwrap_or_default()).collect()
}

/// Every row of every table, and every file next to the database.
async fn snapshot(db: &DatabaseConnection) -> BTreeMap<String, Vec<u8>> {
    let mut all = BTreeMap::new();
    for table in text(db, "SELECT name AS v FROM sqlite_master WHERE type = 'table'".into()).await {
        let columns = text(db, format!("SELECT 'quote(\"' || name || '\")' AS v FROM pragma_table_info('{table}')")).await;
        let row = columns.join(" || ',' || ");
        let rows = text(db, format!("SELECT {row} AS v FROM \"{table}\" ORDER BY 1")).await;
        all.insert(format!("table {table}"), rows.join("\n").into_bytes());
    }
    let mut folders = vec![std::env::current_dir().unwrap()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !path.to_string_lossy().contains("books.db") {
                all.insert(path.display().to_string(), std::fs::read(&path).unwrap());
            }
        }
    }
    all
}

async fn made(app: &App, path: &str, body: Value) -> Value {
    let (status, answer) = app.call(ADMIN, Method::POST, path, Some(body)).await;
    assert!(status.is_success(), "{path}: {status} {answer}");
    answer
}

async fn tool(url: &str, key: &str, name: &str, arguments: Value) -> Value {
    let params = json!({ "name": name, "arguments": arguments });
    let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let answer = client.post(url).bearer_auth(key).json(&message).send().await.unwrap();
    answer.json::<Value>().await.unwrap()["result"].clone()
}

#[test]
fn a_read_only_konto_shows_everything_and_changes_nothing() {
    run(|| async {
        // Encrypted, as a host would have it.
        let file = std::env::current_dir().unwrap().join("books.db");
        let dek = konto_crypto::Dek::generate().unwrap();
        let raw = konto_db::connection::establish_sqlite(&file, Some(&dek)).await.unwrap();
        let mut app = app_on(raw.clone()).await;

        // No company settings and no annual report yet: both used to be saved
        // when somebody first looked.
        let contact = json!({ "contact_type": "company", "name1": "Example" });
        let contact_id = made(&app, "/contacts", contact.clone()).await["id"].as_str().unwrap().to_string();
        let year = json!({ "name": "2026", "start_date": "2026-01-01", "end_date": "2026-12-31" });
        let year_id = made(&app, "/fiscal-years", year).await["id"].as_str().unwrap().to_string();
        let key = made(&app, "/api-keys", json!({ "name": "Script" })).await;
        let (key_id, key) = (key["id"].as_str().unwrap().to_string(), key["key"].as_str().unwrap().to_string());
        UserService::change_password(&app.state.db, ADMIN, "made-up-password").await.unwrap();

        make_read_only(&mut app.state).await.unwrap();
        app.router = build_app(app.state.clone(), "http://localhost");
        let port = serve(app.router.clone(), "127.0.0.1", 0).await;
        let session = app.token(ADMIN);
        let before = snapshot(&raw).await;

        // The database itself takes nothing.
        let write = "UPDATE contacts SET name1 = 'Changed'";
        assert!(app.state.db.execute_unprepared(write).await.is_err());

        // Signing in and renewing it stay.
        let login = json!({ "email": format!("{ADMIN}@example.com"), "password": "made-up-password" });
        let (got, tokens) = app.call(ADMIN, Method::POST, "/auth/login", Some(login)).await;
        assert_eq!(got, StatusCode::OK, "{tokens}");
        let renew = json!({ "refresh_token": tokens["refresh_token"] });
        assert_eq!(app.call(ADMIN, Method::POST, "/auth/refresh", Some(renew)).await.0, StatusCode::OK);

        // Every route: reading answers without trying to write, the rest is refused.
        let open = ["/api/v1/auth/login", "/api/v1/auth/refresh", ASSISTANTS];
        assert!(routes().len() > 150 && routes().contains("/api/v1/setup/complete"), "{}", routes().len());
        for path in routes() {
            let id = if path.starts_with("/api/v1/fiscal-years") { &year_id } else { &contact_id };
            let segment = |p: &'static str| match p {
                "{section}" => "guarantees",
                "{year}" => "2026",
                "{file}" => "logo.png",
                p if p.starts_with('{') => id,
                p => p,
            };
            let at = path.split('/').map(segment).collect::<Vec<_>>().join("/");
            for token in [&session, &key] {
                let (got, body) = status(&app, token, Method::GET, &at).await;
                assert_ne!(got, StatusCode::INTERNAL_SERVER_ERROR, "GET {path}: {body}");
            }
            for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                let revoking = method == Method::DELETE && path == REVOKE;
                let reading = method == Method::POST && (READ_ONLY_POSTS.contains(&path) || open.contains(&path));
                if revoking || reading {
                    continue;
                }
                for token in [&session, &key, ""] {
                    let (got, body) = status(&app, token, method.clone(), &at).await;
                    // 405: there is no such request.
                    let refused = [StatusCode::FORBIDDEN, StatusCode::METHOD_NOT_ALLOWED];
                    let signed_out = token.is_empty() && got == StatusCode::UNAUTHORIZED;
                    assert!(refused.contains(&got) || signed_out, "{method} {path}: {got} {body}");
                }
            }
        }

        // Defaults are shown without being saved.
        let year = format!("/fiscal-years/{year_id}");
        for path in [format!("{year}/annual-report"), format!("{year}/notes/guarantees"), "/settings".into()] {
            let (got, body) = app.call(ADMIN, Method::GET, &path, None).await;
            assert_eq!(got, StatusCode::OK, "{path}: {body}");
        }
        let (_, notes) = app.call(ADMIN, Method::GET, &format!("{year}/notes"), None).await;
        assert_eq!(notes.as_array().unwrap().len(), 8, "{notes}");

        // An assistant looks things up, and its tools cannot write.
        let url = format!("http://127.0.0.1:{port}/api/v1/mcp");
        let found = tool(&url, &key, "find_contacts", json!({ "search": "Example" })).await;
        assert!(found["isError"].is_null(), "{found}");
        let refused = tool(&url, &key, "create_contact", contact).await;
        assert_eq!(refused["isError"], true, "{refused}");

        let after = snapshot(&raw).await;
        let changed: Vec<_> = after.keys().chain(before.keys()).filter(|k| after.get(*k) != before.get(*k)).collect();
        assert!(changed.is_empty(), "{changed:?}");

        // A leaked key can still be taken away, and nothing else comes with it.
        let revoked = app.call(ADMIN, Method::DELETE, &format!("/api-keys/{key_id}"), None).await;
        assert!(revoked.0.is_success(), "{revoked:?}");
        assert_eq!(status(&app, &key, Method::GET, "/api/v1/contacts").await.0, StatusCode::UNAUTHORIZED);
        assert!(app.state.db.execute_unprepared(write).await.is_err());
    });
}
