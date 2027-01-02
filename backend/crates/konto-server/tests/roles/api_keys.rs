//! What an API key may do, and when it stops.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use konto_common::enums::UserRole;
use konto_core::services::api_key_service::ApiKeyService;
use konto_server::access::{READ_ONLY_POSTS, ROUTES};
use konto_server::key_access::{ASSISTANTS, NOT_FOR_KEYS};
use sea_orm::{ConnectionTrait, Statement};
use serde_json::{json, Value};

use crate::harness::*;

const METHODS: [Method; 5] = [Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::PATCH];

/// A new key and its id.
async fn key(app: &App, user: &str, read_only: bool) -> (String, String) {
    let body = json!({ "name": "Shop", "read_only": read_only });
    let (status, made) = app.call(user, Method::POST, "/api-keys", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    (made["key"].as_str().unwrap().into(), made["id"].as_str().unwrap().into())
}

async fn with(app: &App, key: &str, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(format!("/api/v1{path}"))
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
        .unwrap();
    let (status, bytes) = app.send(request).await;
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn get(app: &App, key: &str, path: &str) -> StatusCode {
    with(app, key, Method::GET, path, None).await.0
}

async fn text(app: &App, sql: &str) -> String {
    let query = Statement::from_string(app.state.db.get_database_backend(), sql.to_string());
    let rows = app.state.db.query_all(query).await.unwrap();
    rows.iter().map(|r| r.try_get_by_index::<Option<String>>(0).unwrap().unwrap_or_default() + "\n").collect()
}

fn filled(route: &str) -> String {
    let parts: Vec<&str> = route.split('/').map(|s| if s.starts_with('{') { "none" } else { s }).collect();
    parts.join("/").replace("/api/v1", "")
}

#[test]
fn the_key_is_shown_once_and_only_its_hash_is_kept() {
    run(|| async {
        let app = app().await;
        let (secret, _) = key(&app, ADMIN, true).await;
        assert!(secret.starts_with("konto_") && secret.len() == 70, "{}", secret.len());
        let (other, _) = key(&app, ADMIN, true).await;
        assert_ne!(secret, other);

        let (_, list) = app.call(ADMIN, Method::GET, "/api-keys", None).await;
        let random = &secret[12..];
        assert_eq!(list[1]["start"], secret[..12]);
        assert!(!list.to_string().contains(random) && !list.to_string().contains("hash"));
        let kept = text(&app, "SELECT id || name || start || key_hash FROM api_keys").await;
        let logged = text(&app, "SELECT new_values FROM audit_log WHERE entity_type = 'api_key'").await;
        assert!(logged.contains("Shop"), "{logged}");
        assert!(!kept.contains(random) && !logged.contains(random));

        for bad in [
            json!({ "name": " " }),
            json!({ "name": "x".repeat(101) }),
            json!({ "name": "Old", "expires_on": "2020-01-01" }),
        ] {
            assert_eq!(app.call(ADMIN, Method::POST, "/api-keys", Some(bad)).await.0, StatusCode::BAD_REQUEST);
        }
        // Reading only, unless asked for more.
        let (_, made) = app.call(ADMIN, Method::POST, "/api-keys", Some(json!({ "name": "Plain" }))).await;
        assert_eq!(made["read_only"], true);
    });
}

#[test]
fn a_key_follows_the_role_and_access_of_its_owner() {
    run(|| async {
        let app = app().await;
        let (secret, _) = key(&app, EMPLOYEE, false).await;
        let set = async |role: &str, active: bool| {
            let body = json!({ "email": "x@example.com", "full_name": "X", "role_id": role, "is_active": active });
            app.call(ADMIN, Method::PUT, &format!("/users/{EMPLOYEE}"), Some(body)).await
        };
        assert_eq!(with(&app, &secret, Method::GET, "/auth/me", None).await.1["id"], EMPLOYEE);
        assert_eq!(get(&app, &secret, "/accounts").await, StatusCode::FORBIDDEN);
        set("role-accountant", true).await;
        assert_eq!(get(&app, &secret, "/accounts").await, StatusCode::OK);
        let contact = json!({ "contact_type": "company", "name1": "Example" });
        assert!(with(&app, &secret, Method::POST, "/contacts", Some(contact)).await.0.is_success());
        set("role-accountant", false).await;
        assert_eq!(get(&app, &secret, "/accounts").await, StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn read_only_keys_only_read_even_for_admins() {
    run(|| async {
        let app = app().await;
        let (secret, _) = key(&app, ADMIN, true).await;
        for path in ROUTES.iter().skip(1).flat_map(|(_, paths)| paths.iter()) {
            for method in METHODS {
                let status = with(&app, &secret, method.clone(), &filled(path), None).await.0;
                let reads = method == Method::GET || READ_ONLY_POSTS.contains(path);
                let assistant = method == Method::POST && *path == ASSISTANTS;
                let allowed = (reads || assistant) && !NOT_FOR_KEYS.contains(path);
                assert_eq!(status != StatusCode::FORBIDDEN, allowed, "{method} {path}: {status}");
            }
        }
    });
}

#[test]
fn no_key_reaches_people_sign_ins_or_keys() {
    // A new route about these has to be added to the list.
    for path in ROUTES.iter().skip(1).flat_map(|(_, paths)| paths.iter()) {
        let about = ["/users", "/api-keys", "password", "/access", "invitation", "confirm-iban"].iter().any(|w| path.contains(w));
        assert_eq!(NOT_FOR_KEYS.contains(path), about, "{path}");
    }
    run(|| async {
        let app = app().await;
        let (secret, id) = key(&app, ADMIN, false).await;
        for path in NOT_FOR_KEYS {
            for method in METHODS {
                let status = with(&app, &secret, method.clone(), &filled(path), None).await.0;
                assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
            }
        }
        let own = format!("/api-keys/{id}");
        assert_eq!(with(&app, &secret, Method::DELETE, &own, None).await.0, StatusCode::FORBIDDEN);

        // Creating an employee may create a login as well.
        let mut employee = json!({
            "first_name": "Erin", "last_name": "Example", "email": "erin@example.com", "ahv_number": "756.0000.0000.00",
            "date_of_birth": "1990-01-01", "nationality": "CH", "street": "Street 1", "postal_code": "4000",
            "city": "Basel", "iban": "CH0000000000000000000", "employment_start": "2027-01-01",
            "gross_monthly_salary": 5000.0, "create_user": true, "user_role_id": "role-admin",
        });
        let made = with(&app, &secret, Method::POST, "/employees", Some(employee.clone())).await;
        assert_eq!(made.0, StatusCode::FORBIDDEN, "{}", made.1);
        employee["create_user"] = json!(false);
        let made = with(&app, &secret, Method::POST, "/employees", Some(employee)).await;
        assert!(made.0.is_success(), "{}", made.1);
        assert!(!text(&app, "SELECT email FROM users").await.contains("erin@"));

        // Neither as a refresh token, nor in place of one.
        let refresh = Some(json!({ "refresh_token": secret }));
        let answer = with(&app, &secret, Method::POST, "/auth/refresh", refresh).await;
        assert_eq!(answer.0, StatusCode::UNAUTHORIZED, "{}", answer.1);
    });
}

#[test]
fn owners_manage_their_keys_and_admins_all() {
    run(|| async {
        let app = app().await;
        let (first, first_id) = key(&app, EMPLOYEE, true).await;
        let (second, second_id) = key(&app, ACCOUNTANT, true).await;
        let count = async |user: &str| {
            app.call(user, Method::GET, "/api-keys", None).await.1.as_array().unwrap().len()
        };
        assert_eq!((count(EMPLOYEE).await, count(AUDITOR).await, count(ADMIN).await), (1, 0, 2));
        let revoke = async |user: &str, id: &str| {
            app.status(user, Method::DELETE, &format!("/api-keys/{id}")).await
        };
        assert_eq!(revoke(ACCOUNTANT, &first_id).await, StatusCode::NOT_FOUND);
        assert_eq!(get(&app, &first, "/auth/me").await, StatusCode::OK);
        assert_eq!(revoke(EMPLOYEE, &first_id).await, StatusCode::NO_CONTENT);
        assert_eq!(get(&app, &first, "/auth/me").await, StatusCode::UNAUTHORIZED);
        assert_eq!(revoke(ADMIN, &second_id).await, StatusCode::NO_CONTENT);
        assert_eq!(get(&app, &second, "/auth/me").await, StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn a_key_ends_after_its_last_day_and_notes_when_it_was_used() {
    run(|| async {
        let app = app().await;
        let today = chrono::Utc::now().date_naive();
        let body = json!({ "name": "Today", "expires_on": today });
        let (_, made) = app.call(ADMIN, Method::POST, "/api-keys", Some(body)).await;
        let secret = made["key"].as_str().unwrap();
        assert!(made["last_used_on"].is_null());
        assert_eq!(get(&app, secret, "/auth/me").await, StatusCode::OK);
        let (_, list) = app.call(ADMIN, Method::GET, "/api-keys", None).await;
        assert_eq!((&list[0]["last_used_on"], &list[0]["expired"]), (&json!(today), &json!(false)));

        app.state.db.execute_unprepared("UPDATE api_keys SET expires_on = '2020-01-01'").await.unwrap();
        assert_eq!(get(&app, secret, "/auth/me").await, StatusCode::UNAUTHORIZED);
        assert_eq!(app.call(ADMIN, Method::GET, "/api-keys", None).await.1[0]["expired"], true);
        for wrong in ["konto_", "konto_00", &secret[..69], &secret.to_uppercase()] {
            assert_eq!(get(&app, wrong, "/auth/me").await, StatusCode::UNAUTHORIZED);
        }
    });
}

#[test]
fn the_reference_explains_the_key() {
    run(|| async {
        let app = app().await;
        let request = Request::get("/api-docs/openapi.json").body(Body::empty()).unwrap();
        let (status, body) = app.send(request).await;
        assert_eq!(status, StatusCode::OK);
        let doc: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(doc["components"]["securitySchemes"]["bearer"]["scheme"], "bearer");
        assert!(doc["paths"]["/api/v1/api-keys"]["post"].is_object());
        assert_eq!(doc["paths"]["/api/v1/auth/me"]["get"]["tags"], json!(["auth"]));
        assert!(!doc["paths"].to_string().contains("_handler\""), "named after a source file");
        // Sign-in tokens still work next to keys.
        let token = app.state.jwt.create_access_token(ADMIN, "", UserRole::Admin).unwrap();
        assert_eq!(get(&app, &token, "/api-keys").await, StatusCode::OK);
    });
}

#[test]
fn a_renewed_key_ends_the_old_one_and_keeps_its_limits() {
    run(|| async {
        let app = app().await;
        let (old, id) = key(&app, ACCOUNTANT, true).await;
        let new = ApiKeyService::replace(&app.state.db, &old).await.unwrap().unwrap();
        assert_eq!(get(&app, &old, "/accounts").await, StatusCode::UNAUTHORIZED);
        assert_eq!(get(&app, &new, "/accounts").await, StatusCode::OK);
        assert_eq!(with(&app, &new, Method::POST, "/contacts", Some(json!({}))).await.0, StatusCode::FORBIDDEN);
        assert_eq!(ApiKeyService::replace(&app.state.db, &old).await.unwrap(), None);
        app.call(ACCOUNTANT, Method::DELETE, &format!("/api-keys/{id}"), None).await;
        assert_eq!(ApiKeyService::replace(&app.state.db, &new).await.unwrap(), None);
    });
}
