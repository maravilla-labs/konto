use axum::http::{Method, StatusCode};
use konto_server::startup::serve;
use konto_server::swiss_only::swiss_only;
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};

use crate::harness::{app, run, ADMIN};
use crate::mcp::Assistant;

/// Every path with a method it takes.
fn routes() -> Vec<(Method, &'static str)> {
    let mut found = Vec::new();
    for block in include_str!("../../src/router.rs").split(".route(").skip(1) {
        let Some(path) = block.split('"').nth(1) else { continue };
        let line = block.lines().next().unwrap_or("");
        for (call, method) in
            [("get(", Method::GET), ("post(", Method::POST), ("put(", Method::PUT), ("delete(", Method::DELETE)]
        {
            if line.contains(call) {
                found.push((method, path));
            }
        }
    }
    found
}

#[test]
fn german_books_refuse_payroll_on_every_route() {
    run(|| async {
        let app = app().await;
        app.create(ADMIN, "/fiscal-years", json!({ "name": "2027", "start_date": "2027-01-01", "end_date": "2027-12-31" }))
            .await;
        app.call(ADMIN, Method::GET, "/settings", None).await;
        app.state.db.execute_unprepared("UPDATE company_settings SET chart = 'de-04'").await.unwrap();

        let mut refused = 0;
        for (method, path) in routes() {
            // A new route about pay has to be decided on.
            let about_pay = ["payroll", "salary", "payout", "thirteenth", "payslip", "leaves"];
            let listed = method == Method::GET && (path.ends_with("/leaves") || path == "/api/v1/auth/me/payslips");
            if !about_pay.iter().any(|word| path.contains(word)) || listed {
                continue;
            }
            assert!(swiss_only(&method, path), "{method} {path}");
            let at = path.split('/').map(|p| match p {
                "{year}" => "2027",
                p if p.starts_with('{') => "x",
                p => p,
            });
            let at = at.collect::<Vec<_>>().join("/");
            let at = at.trim_start_matches("/api/v1");
            let (status, answer) = app.call(ADMIN, method.clone(), at, Some(Value::Null)).await;
            assert_eq!((status, answer["error"].as_str()), (StatusCode::BAD_REQUEST, Some("swiss_only")), "{method} {path}");
            refused += 1;
        }
        assert!(refused > 25, "{refused}");

        // The same with an API key, and for an assistant's tool.
        let key = app.call(ADMIN, Method::POST, "/api-keys", Some(json!({ "name": "Script", "read_only": false }))).await.1["key"]
            .as_str()
            .unwrap()
            .to_string();
        let request = axum::http::Request::get("/api/v1/payroll-runs")
            .header("authorization", format!("Bearer {key}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let (status, bytes) = app.send(request).await;
        assert!(status == StatusCode::BAD_REQUEST && String::from_utf8_lossy(&bytes).contains("swiss_only"));

        let port = serve(app.router.clone(), "127.0.0.1", 0).await;
        let assistant = Assistant { address: format!("http://127.0.0.1:{port}/api/v1/mcp"), token: key };
        let started = json!({ "action": "create_payroll_run", "arguments": { "month": 1, "year": 2027 } });
        for (tool, arguments) in [("find_payroll_runs", json!({})), ("add_action", started)] {
            let answer = assistant.tool(tool, arguments).await;
            assert_eq!(answer["isError"], true, "{answer}");
            assert!(answer.to_string().contains("Swiss rules"), "{answer}");
        }

        // The bexio journal, by screen and by what assistants use: the same route.
        let (status, answer) = journal_upload(&app).await;
        assert_eq!((status, answer["error"].as_str()), (StatusCode::BAD_REQUEST, Some("swiss_only")), "{answer}");
    });
}

async fn journal_upload(app: &crate::harness::App) -> (StatusCode, Value) {
    let part = |name: &str, extra: &str, value: &str| {
        format!("--X\r\nContent-Disposition: form-data; name=\"{name}\"{extra}\r\n\r\n{value}\r\n")
    };
    let body = part("import_type", "", "journal") + &part("file", "; filename=\"journal.xlsx\"", "made up") + "--X--\r\n";
    let request = axum::http::Request::post("/api/v1/import/upload")
        .header("authorization", format!("Bearer {}", app.token(ADMIN)))
        .header("content-type", "multipart/form-data; boundary=X")
        .body(axum::body::Body::from(body))
        .unwrap();
    let (status, bytes) = app.send(request).await;
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}
