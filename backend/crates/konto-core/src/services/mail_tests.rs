//! Sending against providers and a mail server that exist only in the test.
#![allow(clippy::unwrap_used)]

use konto_common::error::AppError;
use konto_migration::Migrator;
use sea_orm::{Database, DatabaseConnection};
use sea_orm_migration::MigratorTrait;
use serde_json::{json, Value};

use super::email_service::{EmailService, NewSettings, HIDDEN};
use super::mail_fakes::{mail_server, provider, BASE};
use super::invoice_service::{InvoiceService, LineInput};

async fn books() -> DatabaseConnection {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db
}

fn settings(provider: &str, secret: &str) -> NewSettings {
    NewSettings {
        provider: provider.into(),
        smtp_host: "mail.example.com".into(),
        smtp_port: 587,
        smtp_username: "mailer".into(),
        smtp_password: Some(secret.into()),
        smtp_encryption: "none".into(),
        from_email: "office@example.com".into(),
        from_name: "Example, Söhne & Co.".into(),
        reply_to_email: Some("answers@example.com".into()),
        bcc_email: Some("archive@example.com".into()),
        is_active: true,
    }
}

async fn with(provider: &str) -> DatabaseConnection {
    let db = books().await;
    EmailService::update_settings(&db, settings(provider, "k3y-secret")).await.unwrap();
    db
}

async fn send(db: &DatabaseConnection, subject: &str) -> Result<(), AppError> {
    let pdf: &[u8] = b"%PDF-1.4";
    EmailService::send_email(db, "customer@example.org", subject, "Hello\n<you>", vec![("R-1.pdf", pdf)]).await
}

fn code(result: Result<impl Sized, AppError>) -> &'static str {
    match result {
        Err(AppError::Refused { code, message }) => {
            assert!(!message.contains("k3y"));
            code
        }
        Err(e) => panic!("{e}"),
        Ok(_) => "sent",
    }
}

fn body(request: &str) -> Value {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[tokio::test]
async fn resend_gets_everything() {
    let db = with("resend").await;
    let seen = provider(vec![(200, json!({ "id": "1" }))]).await;
    send(&db, "Invoice\r\nR-1").await.unwrap();
    let request = seen.lock().unwrap()[0].clone();
    assert!(request.starts_with("POST /emails ") && request.contains("authorization: Bearer k3y-secret\r\n"));
    assert!(request.contains("idempotency-key: "));
    assert_eq!(body(&request), json!({
        "from": "\"Example, Söhne & Co.\" <office@example.com>", "to": ["customer@example.org"],
        "reply_to": "answers@example.com", "bcc": ["archive@example.com"],
        "subject": "Invoice R-1", "text": "Hello\n<you>",
        "attachments": [{ "filename": "R-1.pdf", "content": "JVBERi0xLjQ=" }],
    }));
}

#[tokio::test]
async fn brevo_gets_everything() {
    let db = with("brevo").await;
    let seen = provider(vec![(201, json!({ "messageId": "1" }))]).await;
    send(&db, "Invoice R-1").await.unwrap();
    let request = seen.lock().unwrap()[0].clone();
    assert!(request.starts_with("POST /smtp/email ") && request.contains("api-key: k3y-secret\r\n"));
    let mut body = body(&request);
    let id = body["headers"]["idempotencyKey"].take();
    assert!(uuid::Uuid::parse_str(id.as_str().unwrap()).is_ok());
    assert_eq!(body, json!({
        "sender": { "email": "office@example.com", "name": "Example, Söhne & Co." },
        "to": [{ "email": "customer@example.org" }], "replyTo": { "email": "answers@example.com" },
        "bcc": [{ "email": "archive@example.com" }], "subject": "Invoice R-1",
        "textContent": "Hello\n<you>",
        "htmlContent": "<!DOCTYPE html><html><body><p>Hello<br>\n&lt;you&gt;</p></body></html>",
        "attachment": [{ "name": "R-1.pdf", "content": "JVBERi0xLjQ=" }], "headers": { "idempotencyKey": null },
    }));
}

#[tokio::test]
async fn refusals_are_explained() {
    let resend = |status, name: &str, message: &str| (status, json!({ "name": name, "message": message }));
    let brevo = |status, code: &str, message: &str| (status, json!({ "code": code, "message": message }));
    for (name, answer, expected) in [
        ("resend", resend(401, "validation_error", "API key is invalid"), "mail_key"),
        ("resend", resend(400, "validation_error", "API key is invalid"), "mail_key"),
        ("resend", resend(403, "suspended_api_key", "This API key is suspended"), "mail_key"),
        ("resend", resend(403, "validation_error", "The x domain is not verified. k3y-secret"), "mail_sender"),
        ("resend", resend(429, "daily_quota_exceeded", ""), "mail_quota"),
        ("resend", resend(422, "invalid_attachment", ""), "mail_refused"),
        ("resend", resend(302, "", ""), "mail_refused"),
        ("resend", resend(500, "", ""), "mail_unclear"),
        ("brevo", brevo(401, "unauthorized", "Key not found"), "mail_key"),
        ("brevo", brevo(401, "unauthorized", "unrecognised IP address 203.0.113.1"), "mail_address"),
        ("brevo", brevo(402, "not_enough_credits", ""), "mail_quota"),
        ("brevo", brevo(403, "permission_denied", ""), "mail_account"),
        ("brevo", brevo(400, "invalid_parameter", "valid sender email required"), "mail_sender"),
        ("brevo", brevo(400, "invalid_parameter", "email is not valid in to"), "mail_refused"),
    ] {
        let db = with(name).await;
        provider(vec![answer.clone()]).await;
        assert_eq!(code(send(&db, "Refused").await), expected, "{answer:?}");
    }
    let db = with("resend").await;
    BASE.set("http://127.0.0.1:1".into());
    assert_eq!(code(send(&db, "Nobody there").await), "mail_unreachable");
}

#[tokio::test]
async fn an_unclear_email_is_not_sent_twice() {
    let id = |request: &String| {
        let line = request.lines().find(|l| l.starts_with("idempotency-key")).map(str::to_string);
        line.unwrap_or_else(|| body(request)["headers"]["idempotencyKey"].to_string())
    };
    for (name, again) in [
        ("resend", (200, json!({ "id": "1" }))),
        ("resend", (409, json!({ "name": "invalid_idempotent_request" }))),
        ("brevo", (400, json!({ "code": "duplicate_parameter" }))),
    ] {
        let db = with(name).await;
        let seen = provider(vec![(0, json!({})), again, (200, json!({}))]).await;
        assert_eq!(code(send(&db, "Unclear").await), "mail_unclear");
        assert_eq!(seen.lock().unwrap().len(), 1, "no attempt by itself");
        send(&db, "Unclear").await.unwrap();
        // On purpose this time.
        send(&db, "Unclear").await.unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(id(&seen[0]), id(&seen[1]));
        assert_ne!(id(&seen[1]), id(&seen[2]));
    }
}

#[tokio::test]
async fn waits_when_asked_to_slow_down() {
    let db = with("resend").await;
    let slow = (429, json!({ "name": "rate_limit_exceeded" }));
    let seen = provider(vec![slow.clone(), (200, json!({}))]).await;
    send(&db, "Soon").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2);
    provider(vec![slow.clone(), slow.clone(), slow]).await;
    assert_eq!(code(send(&db, "Later").await), "mail_busy");
}

#[tokio::test]
async fn large_files_fit_or_are_refused_first() {
    let ten = vec![0; 10 * 1024 * 1024];
    let files = |n| (0..n).map(|_| ("a.pdf", ten.as_slice())).collect::<Vec<_>>();
    for (name, fits) in [("brevo", 1), ("resend", 2)] {
        let db = with(name).await;
        provider(vec![(200, json!({}))]).await;
        let to = "customer@example.org";
        assert_eq!(code(EmailService::send_email(&db, to, "A", "B", files(fits + 1)).await), "mail_too_large");
        EmailService::send_email(&db, to, "A", "B", files(fits)).await.unwrap();
    }
}

#[tokio::test]
async fn brevo_is_asked_about_the_sender() {
    let senders = |active| (200, json!({ "senders": [{ "email": "Office@example.com", "active": active }] }));
    let domains = |ok| (200, json!({ "domains": [{ "domain_name": "example.com", "authenticated": ok }], "total_pages": 1 }));
    let db = with("brevo").await;
    let test = async || code(EmailService::send_test_email(&db, None, true).await);
    provider(vec![senders(false), domains(false)]).await;
    assert_eq!(test().await, "mail_sender");
    for known in [vec![senders(true)], vec![senders(false), domains(true)]] {
        provider(known.into_iter().chain([(201, json!({}))]).collect()).await;
        assert_eq!(test().await, "sent");
    }
    // Without an answer to the question, sending has to show it.
    provider(vec![(401, json!({})), (401, json!({ "code": "unauthorized" }))]).await;
    assert_eq!(test().await, "mail_key");
}

#[tokio::test]
async fn a_mail_server_works_and_is_explained() {
    let db = books().await;
    let server = async |port, encryption: &str| {
        let user = if encryption == "none" { "" } else { "mailer" };
        let host = NewSettings { smtp_host: "127.0.0.1".into(), smtp_port: port, smtp_username: user.into(),
            is_active: false, ..settings("smtp", "pw") };
        EmailService::update_settings(&db, NewSettings { smtp_encryption: encryption.into(), ..host }).await.unwrap();
        EmailService::send_test_email(&db, None, true).await
    };
    let (port, seen) = mail_server("", 0).await;
    assert_eq!(server(port, "none").await.unwrap(), "answers@example.com");
    let all = seen.lock().unwrap().concat();
    assert!(all.contains("RCPT TO:<archive@example.com>") && all.contains("Reply-To: answers@example.com"));
    assert!(!all.contains("Bcc:"), "nobody sees the copy");
    // Not switched on yet, so nothing but the test goes out.
    assert!(matches!(send(&db, "Invoice").await, Err(AppError::BadRequest(_))));
    assert_eq!(code(server(port, "starttls").await), "mail_encryption");
    for (command, number, expected) in [
        ("EHLO", 535, "mail_key"),
        ("MAIL", 553, "mail_refused"),
        ("RCPT", 451, "mail_busy"),
        ("DATA", 552, "mail_too_large"),
    ] {
        let (port, _) = mail_server(command, number).await;
        assert_eq!(code(server(port, "none").await), expected, "{command}");
    }
    assert_eq!(code(server(1, "none").await), "mail_unreachable");
}

#[tokio::test]
async fn a_password_never_goes_out_unencrypted() {
    let db = books().await;
    let (port, seen) = mail_server("", 0).await;
    let host = NewSettings { smtp_host: "127.0.0.1".into(), smtp_port: port, ..settings("smtp", "k3y-smtp") };
    EmailService::update_settings(&db, host).await.unwrap();
    // This server offers no encryption, as if somebody had hidden it.
    assert_eq!(code(EmailService::send_test_email(&db, None, true).await), "mail_encryption");
    let seen = seen.lock().unwrap().concat();
    assert!(!seen.contains("AUTH") && !seen.contains("MAIL"), "{seen}");
}

#[tokio::test]
async fn weaker_encryption_needs_the_password_again() {
    let db = books().await;
    let save = async |encryption: &str, secret: &str| {
        let new = NewSettings { smtp_encryption: encryption.into(), ..settings("smtp", secret) };
        EmailService::update_settings(&db, new).await
    };
    save("starttls", "k3y-smtp").await.unwrap();
    save("ssl", HIDDEN).await.unwrap();
    assert_eq!(code(save("none", HIDDEN).await), "mail_secret_needed");
    save("none", "k3y-smtp").await.unwrap();
    save("none", HIDDEN).await.unwrap();
    assert_eq!(save("ssl", HIDDEN).await.unwrap().smtp_password, "k3y-smtp");
}

#[tokio::test]
async fn a_key_stays_with_its_provider() {
    let db = books().await;
    let save = async |provider: &str, host: &str, secret: &str| {
        let new = NewSettings { smtp_host: host.into(), ..settings(provider, secret) };
        EmailService::update_settings(&db, new).await
    };
    assert_eq!(code(save("resend", "", "").await), "mail_secret_needed");
    save("smtp", "mail.example.com", "k3y-smtp").await.unwrap();
    assert_eq!(save("smtp", "mail.example.com", HIDDEN).await.unwrap().smtp_password, "k3y-smtp");
    for (provider, host) in [("smtp", "other.example.com"), ("resend", "mail.example.com"), ("brevo", "")] {
        assert_eq!(code(save(provider, host, HIDDEN).await), "mail_secret_needed", "{provider} {host}");
        assert_eq!(EmailService::get_settings(&db).await.unwrap().unwrap().smtp_password, "k3y-smtp");
    }
    let resend = save("resend", "evil.example.com", " k3y-resend\n").await.unwrap();
    assert_eq!((resend.smtp_password.as_str(), resend.smtp_host.as_str()), ("k3y-resend", ""));
    assert_eq!(code(save("brevo", "", HIDDEN).await), "mail_secret_needed");
    assert_eq!(code(save("smtp", "", HIDDEN).await), "mail_secret_needed");
    assert_eq!(code(save("brevo", "", "xsmtpsib-1").await), "mail_smtp_key");
    assert!(matches!(save("other", "", "x").await, Err(AppError::BadRequest(_))));
}

#[tokio::test]
async fn a_test_email_goes_to_one_address_and_changes_nothing() {
    use konto_db::entities::{contact, invoice};
    use sea_orm::{ActiveModelTrait, ConnectionTrait, EntityTrait, Set};

    let db = with("resend").await;
    let seen = provider(vec![(200, json!({ "id": "1" }))]).await;
    let now = chrono::Utc::now().naive_utc();
    contact::ActiveModel {
        id: Set("client".into()),
        contact_type: Set("company".into()),
        name1: Set("Invented Ltd".into()),
        email: Set(Some("customer@example.org".into())),
        is_active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let day = |d| chrono::NaiveDate::from_ymd_opt(2027, 1, d).unwrap();
    let line = LineInput {
        description: "Work".into(),
        quantity: 1.into(),
        unit_price: 100.into(),
        vat_rate_id: None,
        account_id: None,
        discount_percent: None,
    };
    let id = InvoiceService::create(&db, "client", None, day(5), day(25), None, None, None, None, vec![line], None, None, None, None, None)
        .await
        .unwrap()
        .id;
    let before = invoice::Entity::find_by_id(&id).one(&db).await.unwrap();

    super::test_mail::send(&db, &id, None, "me@example.com", "mail-test-user").await.unwrap();

    let request = seen.lock().unwrap().join("");
    assert!(request.contains("me@example.com") && request.contains("[TEST] ") && request.contains("DRAFT.pdf"));
    assert!(!request.contains("\"bcc\"") && !request.contains("\"cc\""), "no copies");
    assert!(!request.contains("\"to\":[\"customer"), "not to the customer");
    assert_eq!(invoice::Entity::find_by_id(&id).one(&db).await.unwrap(), before);
}
