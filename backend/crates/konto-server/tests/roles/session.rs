use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use konto_common::enums::UserRole;
use sea_orm::ConnectionTrait;
use serde_json::json;

use crate::harness::*;

#[test]
fn role_change_and_deactivation_apply_to_tokens_already_issued() {
    run(|| async {
        let app = app().await;
        let set = |role: &str, active: bool| {
            json!({ "email": "x@example.com", "full_name": "X", "role_id": role, "is_active": active })
        };
        let user = format!("/users/{EMPLOYEE}");
        let refresh = app
            .state
            .jwt
            .create_refresh_token(EMPLOYEE, "x@example.com", UserRole::Admin)
            .unwrap();
        let refresh = json!({ "refresh_token": refresh });

        assert_eq!(app.status(EMPLOYEE, Method::GET, "/accounts").await, StatusCode::FORBIDDEN);
        app.call(ADMIN, Method::PUT, &user, Some(set("role-accountant", true))).await;
        assert_eq!(app.status(EMPLOYEE, Method::GET, "/accounts").await, StatusCode::OK);

        // A refreshed token carries the current role, not the one it was issued with.
        let (status, pair) = app.call("", Method::POST, "/auth/refresh", Some(refresh.clone())).await;
        assert_eq!(status, StatusCode::OK);
        let claims = app.state.jwt.verify_token(pair["access_token"].as_str().unwrap()).unwrap();
        assert_eq!(claims.role, UserRole::Accountant);

        app.call(ADMIN, Method::PUT, &user, Some(set("role-accountant", false))).await;
        assert_eq!(app.status(EMPLOYEE, Method::GET, "/accounts").await, StatusCode::UNAUTHORIZED);
        assert_eq!(app.status(EMPLOYEE, Method::GET, "/auth/me").await, StatusCode::UNAUTHORIZED);
        let (status, _) = app.call("", Method::POST, "/auth/refresh", Some(refresh)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(app.status("u-unknown", Method::GET, "/auth/me").await, StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn a_role_nobody_knows_gets_the_least_rights() {
    run(|| async {
        let app = app().await;
        app.state
            .db
            .execute_unprepared("UPDATE roles SET name = 'consultant' WHERE id = 'role-accountant'")
            .await
            .unwrap();
        assert_eq!(app.status(ACCOUNTANT, Method::GET, "/accounts").await, StatusCode::FORBIDDEN);
    });
}

#[test]
fn only_logo_and_avatars_are_served_without_login() {
    run(|| async {
        let app = app().await;
        for file in ["logo.png", "notes.txt", "avatars/u1.png", "receipts/r1.pdf"] {
            std::fs::write(format!("uploads/{file}"), "data").unwrap();
        }
        for (path, open) in [
            ("logo.png", true),
            ("avatars/u1.png", true),
            ("receipts/r1.pdf", false),
            ("notes.txt", false),
            ("receipts%2Fr1.pdf", false),
            ("avatars/..%2Freceipts%2Fr1.pdf", false),
            ("avatars/../receipts/r1.pdf", false),
            ("avatars%2F..%2Freceipts%2Fr1.pdf", false),
            ("logo.%2F..%2Freceipts%2Fr1.pdf", false),
            ("avatars/%2e%2e%2freceipts%2fr1.pdf", false),
            ("avatars", false),
            ("avatars/", false),
            ("", false),
        ] {
            let request = Request::get(format!("/uploads/{path}")).body(Body::empty()).unwrap();
            let (status, body) = app.send(request).await;
            assert_eq!(status == StatusCode::OK, open, "{path}: {status}");
            assert_eq!(body == b"data", open, "{path}");
        }
    });
}

#[test]
fn stored_smtp_password_is_never_sent_out() {
    run(|| async {
        let app = app().await;
        let settings = json!({ "smtp_host": "mail.example.com", "smtp_port": 587,
            "smtp_username": "mailer", "smtp_password": "s3cret-pw", "smtp_encryption": "tls",
            "from_email": "a@example.com", "from_name": "A", "is_active": true });
        let (status, answer) =
            app.call(ADMIN, Method::PUT, "/settings/email", Some(settings)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let (status, read) = app.call(ADMIN, Method::GET, "/settings/email", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!answer.to_string().contains("s3cret-pw") && !read.to_string().contains("s3cret-pw"));

        // It does not follow to another server or provider, and the reason has a code to translate.
        let mut other = json!({ "smtp_host": "other.example.com", "smtp_port": 587, "smtp_username": "mailer",
            "smtp_password": "********", "smtp_encryption": "tls", "from_email": "a@example.com", "from_name": "A" });
        for provider in ["smtp", "resend", "brevo"] {
            other["provider"] = json!(provider);
            let (status, answer) = app.call(ADMIN, Method::PUT, "/settings/email", Some(other.clone())).await;
            assert_eq!((status, &answer["error"]), (StatusCode::BAD_REQUEST, &json!("mail_secret_needed")));
        }
        let key = json!({ "provider": "resend", "smtp_password": "re_s3cret-pw", "from_email": "a@example.com",
            "from_name": "A" });
        let (status, answer) = app.call(ADMIN, Method::PUT, "/settings/email", Some(key)).await;
        assert_eq!((status, &answer["provider"]), (StatusCode::OK, &json!("resend")), "{answer}");
        assert!(!answer.to_string().contains("s3cret-pw"));
    });
}
