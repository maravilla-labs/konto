use axum::http::{Method, StatusCode};
use serde_json::{json, Value};

use crate::harness::*;

fn account(id: &str, role: &str, is_active: bool) -> Option<Value> {
    Some(json!({ "email": format!("{id}@example.com"), "full_name": id, "role_id": role,
                 "is_active": is_active }))
}

#[test]
fn the_last_active_admin_stays() {
    run(|| async {
        let app = app().await;
        let put = async |id: &str, role: &str, active: bool| {
            let path = format!("/users/{id}");
            app.call(ADMIN, Method::PUT, &path, account(id, role, active)).await.0
        };
        assert_eq!(put(ADMIN, "role-accountant", true).await, StatusCode::CONFLICT);
        assert_eq!(put(ADMIN, "role-admin", false).await, StatusCode::CONFLICT);
        // Other changes, and changes to other users, are not affected.
        assert_eq!(put(ADMIN, "role-admin", true).await, StatusCode::OK);
        assert_eq!(put(AUDITOR, "role-auditor", false).await, StatusCode::OK);
        // An inactive second admin does not count, an active one does.
        assert_eq!(put(ACCOUNTANT, "role-admin", false).await, StatusCode::OK);
        assert_eq!(put(ADMIN, "role-accountant", true).await, StatusCode::CONFLICT);
        assert_eq!(put(ACCOUNTANT, "role-admin", true).await, StatusCode::OK);
        assert_eq!(put(ADMIN, "role-accountant", true).await, StatusCode::OK);
        assert_eq!(app.status(ADMIN, Method::GET, "/users").await, StatusCode::FORBIDDEN);
    });
}
