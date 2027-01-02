//! A Konto that its host made read-only. In a process of its own, because the
//! switch holds for the whole process.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

#[path = "roles/harness.rs"]
mod harness;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use harness::{app, run, App, ADMIN};
use konto_server::access::{make_read_only, READ_ONLY_POSTS, ROUTES};
use konto_server::startup::serve;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn status(app: &App, token: &str, method: Method, path: &str) -> StatusCode {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    app.router.clone().oneshot(request).await.unwrap().status()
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
        let app = app().await;
        let contact = json!({ "contact_type": "company", "name1": "Example" });
        let before = app.call(ADMIN, Method::POST, "/contacts", Some(contact.clone())).await;
        assert!(before.0.is_success(), "{before:?}");
        let (_, key) = app.call(ADMIN, Method::POST, "/api-keys", Some(json!({ "name": "Script" }))).await;
        let (id, key) = (key["id"].as_str().unwrap().to_string(), key["key"].as_str().unwrap().to_string());
        let port = serve(app.router.clone(), "127.0.0.1", 0).await;
        make_read_only();

        // Every route there is, with a sign-in and with a key that could write.
        let session = app.token(ADMIN);
        let public = ["/api/v1/auth/login", "/api/v1/auth/refresh", "/api/v1/setup/complete"];
        for path in ROUTES.iter().flat_map(|(_, paths)| paths.iter()) {
            if public.contains(path) || *path == "/api/v1/mcp" {
                continue;
            }
            let at = path.split('/').map(|p| if p.starts_with('{') { "1" } else { p }).collect::<Vec<_>>().join("/");
            for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                let revoking = method == Method::DELETE && *path == "/api/v1/api-keys/{id}";
                if revoking || (method == Method::POST && READ_ONLY_POSTS.contains(path)) {
                    continue;
                }
                for token in [&session, &key] {
                    let got = status(&app, token, method.clone(), &at).await;
                    let refused = [StatusCode::FORBIDDEN, StatusCode::METHOD_NOT_ALLOWED];
                    assert!(refused.contains(&got), "{method} {path}: {got}");
                }
            }
        }

        // Reading and exporting go on.
        let one = format!("/contacts/{}", before.1["id"].as_str().unwrap());
        assert_eq!(app.call(ADMIN, Method::GET, &one, None).await.0, StatusCode::OK);
        for path in ["/api/v1/contacts?format=csv", "/api/v1/journal", "/api/v1/settings"] {
            assert_eq!(status(&app, &key, Method::GET, path).await, StatusCode::OK, "{path}");
        }
        assert_ne!(status(&app, &session, Method::POST, "/api/v1/reports/vat/xml").await, StatusCode::FORBIDDEN);

        // An assistant looks things up, and its tools cannot write.
        let url = format!("http://127.0.0.1:{port}/api/v1/mcp");
        let found = tool(&url, &key, "find_contacts", json!({ "search": "Example" })).await;
        assert!(found["isError"].is_null(), "{found}");
        let refused = tool(&url, &key, "create_contact", contact).await;
        assert_eq!(refused["isError"], true, "{refused}");
        let (_, all) = app.call(ADMIN, Method::GET, "/contacts", None).await;
        assert_eq!(all["total"], 1, "{all}");

        // A leaked key can still be taken away.
        let revoked = app.call(ADMIN, Method::DELETE, &format!("/api-keys/{id}"), None).await;
        assert!(revoked.0.is_success(), "{revoked:?}");
    });
}
