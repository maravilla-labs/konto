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

#[test]
fn people_are_invited_without_a_password() {
    run(|| async {
        let app = app().await;
        let german = Some(json!({ "language": "de" }));
        assert_eq!(app.call(ADMIN, Method::PUT, "/auth/me/language", german).await.0, StatusCode::OK);
        let invite = json!({ "email": " trustee@example.com ", "full_name": "Trustee", "role_id": "role-accountant" });
        let (status, user) = app.call(ADMIN, Method::POST, "/users", Some(invite.clone())).await;
        assert_eq!((status, user["email"].as_str()), (StatusCode::OK, Some("trustee@example.com")));
        assert_eq!(user["language"], "de");
        assert_eq!(app.call(ADMIN, Method::POST, "/users", Some(invite)).await.0, StatusCode::CONFLICT);
        for password in ["", "changeme"] {
            let login = json!({ "email": "trustee@example.com", "password": password });
            let (status, _) = app.call("", Method::POST, "/auth/login", Some(login)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let nobody = json!({ "email": " ", "full_name": "", "role_id": "role-employee" });
        assert_eq!(app.call(ADMIN, Method::POST, "/users", Some(nobody)).await.0, StatusCode::BAD_REQUEST);
    });
}

#[test]
fn existing_employees_get_a_login() {
    run(|| async {
        let app = app().await;
        let employee = async |email: Value| {
            let body = json!({
                "first_name": "Erin", "last_name": "Example", "email": email, "ahv_number": "756.0000.0000.00",
                "date_of_birth": "1990-01-01", "nationality": "CH", "street": "Street 1", "postal_code": "4000",
                "city": "Basel", "iban": "CH0000000000000000000", "employment_start": "2027-01-01",
                "gross_monthly_salary": 5000.0,
            });
            let (status, json) = app.call(ADMIN, Method::POST, "/employees", Some(body)).await;
            assert!(status.is_success(), "{status} {json}");
            json["employee"]["id"].as_str().unwrap().to_string()
        };
        let role = || Some(json!({ "role_id": "role-employee" }));
        let grant = async |id: &str| app.call(ADMIN, Method::POST, &format!("/employees/{id}/access"), role()).await;

        let erin = employee(json!("erin@example.com")).await;
        let (status, login) = grant(&erin).await;
        assert_eq!(status, StatusCode::OK, "{login}");
        let sign_in = json!({ "email": "erin@example.com", "password": login["temp_password"] });
        assert_eq!(app.call("", Method::POST, "/auth/login", Some(sign_in)).await.0, StatusCode::OK);
        assert_eq!(grant(&erin).await.0, StatusCode::CONFLICT);

        // Somebody who could sign in before is linked and keeps role and password.
        let known = employee(json!(format!("{ACCOUNTANT}@example.com"))).await;
        let (status, login) = grant(&known).await;
        assert_eq!((status, login["user_id"].as_str()), (StatusCode::OK, Some(ACCOUNTANT)));
        assert!(login["temp_password"].is_null());
        let (_, user) = app.call(ADMIN, Method::GET, &format!("/users/{ACCOUNTANT}"), None).await;
        assert_eq!((user["role_name"].as_str(), user["employee_id"].as_str()), (Some("accountant"), Some(known.as_str())));

        // One login never belongs to two employees, and it needs an address.
        assert_eq!(grant(&employee(json!("erin@example.com")).await).await.0, StatusCode::CONFLICT);
        assert_eq!(grant(&employee(Value::Null).await).await.0, StatusCode::BAD_REQUEST);
    });
}
