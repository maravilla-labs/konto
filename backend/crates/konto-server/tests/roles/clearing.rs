//! Emptying a field that was filled before.

use axum::http::Method;
use serde_json::{Value, json};

use crate::harness::*;
use crate::mcp::assistants;

async fn put(app: &App, path: &str, body: Value) -> Value {
    let (status, answer) = app.call(ADMIN, Method::PUT, path, Some(body)).await;
    assert!(status.is_success(), "{path}: {answer}");
    app.call(ADMIN, Method::GET, path, None).await.1
}

#[test]
fn a_filled_field_can_be_emptied() {
    run(|| async {
        let app = app().await;
        app.status(ADMIN, Method::GET, "/settings").await;
        let body = json!({ "contact_type": "company", "name1": "Example Ltd", "phone": "1", "notes": "n", "email": "a@example.com" });
        let id = app.create(ADMIN, "/contacts", body).await;
        let path = format!("/contacts/{id}");
        // What is left out stays; null and an empty text empty a field.
        let now = put(&app, &path, json!({ "phone": null, "notes": "" })).await;
        assert_eq!((&now["phone"], &now["notes"], &now["email"]), (&Value::Null, &Value::Null, &json!("a@example.com")), "{now}");

        let body = json!({ "name": "Site", "contact_id": id, "budget_hours": "10", "end_date": "2027-03-01" });
        let project = app.create(ADMIN, "/projects", body).await;
        let path = format!("/projects/{project}");
        let now = put(&app, &path, json!({ "budget_hours": null, "end_date": "", "contact_id": null })).await;
        assert_eq!((&now["budget_hours"], &now["end_date"], &now["contact_id"]), (&Value::Null, &Value::Null, &Value::Null), "{now}");
        assert_eq!(now["name"], "Site");

        // The same through an assistant.
        let me = assistants(&app).await(ADMIN);
        let path = format!("/contacts/{id}");
        me.ok("update_contact", json!({ "contact_id": id, "email": "" })).await;
        assert_eq!(app.call(ADMIN, Method::GET, &path, None).await.1["email"], Value::Null);
        me.refused("update_contact", json!({ "contact_id": "", "email": "b@example.com" })).await;
    });
}
