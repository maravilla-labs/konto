//! The address for assistants, over a real connection: its tools call the
//! server they belong to.

use axum::http::{Method, StatusCode};
use konto_server::startup::serve;
use serde_json::{json, Value};

use crate::harness::*;

struct Assistant {
    address: String,
    token: String,
}

impl Assistant {
    async fn send(&self, message: Value) -> (StatusCode, Value) {
        let request = reqwest::Client::builder().no_proxy().build().unwrap().post(&self.address);
        let answer = request.bearer_auth(&self.token).json(&message).send().await.unwrap();
        (answer.status(), answer.json().await.unwrap_or_default())
    }

    async fn tool(&self, name: &str, arguments: Value) -> Value {
        let params = json!({ "name": name, "arguments": arguments });
        self.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params })).await.1["result"].clone()
    }
}

#[test]
fn an_assistant_works_as_the_person_who_let_it_in() {
    run(|| async {
        let app = app().await;
        let port = serve(app.router.clone(), "127.0.0.1", 0).await;
        let address = format!("http://127.0.0.1:{port}/api/v1/mcp");
        let of = |user: &str| Assistant { address: address.clone(), token: app.token(user) };
        let accountant = of(ACCOUNTANT);

        let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25" } });
        assert_eq!(accountant.send(hello.clone()).await.1["result"]["serverInfo"]["name"], "konto");
        let stranger = Assistant { address: address.clone(), token: "wrong".into() };
        assert_eq!(stranger.send(hello).await.0, StatusCode::UNAUTHORIZED);
        let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(accountant.send(note).await.0, StatusCode::ACCEPTED);
        let list = accountant.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).await.1;
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 26);
        assert!(!list.to_string().contains("on this computer"));

        let contact = json!({ "contact_type": "company", "name1": "Example GmbH" });
        let made = accountant.tool("create_contact", contact.clone()).await;
        assert!(made["isError"].is_null(), "{made}");
        assert!(made["content"][0]["text"].as_str().unwrap().contains("at http://localhost"));
        let found = accountant.tool("find_contacts", json!({ "search": "Example" })).await;
        assert!(found["content"][1]["text"].as_str().unwrap().contains("Example GmbH"));

        // The role in the database decides, not the token.
        for (user, tool, given) in [(AUDITOR, "create_contact", contact.clone()), (EMPLOYEE, "find_contacts", json!({}))] {
            let refused = of(user).tool(tool, given).await;
            assert_eq!(refused["isError"], true, "{user}: {refused}");
            assert!(refused["content"][0]["text"].as_str().unwrap().starts_with("Not allowed"), "{refused}");
        }

        // A key that may only read lets an assistant in, but not change anything.
        let body = json!({ "name": "Assistant", "read_only": true });
        let (_, made) = app.call(ACCOUNTANT, Method::POST, "/api-keys", Some(body)).await;
        let reader = Assistant { address: address.clone(), token: made["key"].as_str().unwrap().into() };
        assert!(reader.tool("find_contacts", json!({})).await["isError"].is_null());
        let refused = reader.tool("create_contact", contact.clone()).await;
        assert_eq!(refused["isError"], true);
        assert!(refused["content"][0]["text"].as_str().unwrap().contains("only given permission to read"), "{refused}");

        let page = accountant.tool("open_in_konto", json!({ "page": "dashboard" })).await;
        assert!(page["content"][1]["text"].as_str().unwrap().contains("http://localhost/dashboard"), "{page}");
        // A path would mean a file on the server.
        let file = json!({ "target": "project", "target_id": "p1", "path": "/etc/hosts" });
        assert_eq!(accountant.tool("attach_file", file).await["isError"], true);
    });
}
