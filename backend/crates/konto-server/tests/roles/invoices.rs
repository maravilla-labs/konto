use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use sea_orm::ConnectionTrait;
use serde_json::json;

use crate::harness::{app, expense, run, App, ADMIN, AUDITOR, EMPLOYEE};

#[test]
fn a_draft_can_be_previewed_by_those_who_may_see_it() {
    run(|| async {
        let app = app().await;
        app.status(ADMIN, Method::GET, "/settings").await;
        app.state.db.execute_unprepared("UPDATE company_settings SET legal_name = 'Muster GmbH'").await.unwrap();
        let contact = app
            .create(ADMIN, "/contacts", json!({ "contact_type": "company", "name1": "Example Ltd" }))
            .await;
        let line = json!({ "description": "Consulting", "quantity": "2", "unit_price": "100.00" });
        let invoice = json!({ "contact_id": contact, "issue_date": "2027-01-10",
                              "due_date": "2027-02-09", "lines": [line] });
        let id = app.create(ADMIN, "/invoices", invoice).await;
        let path = format!("/invoices/{id}/preview");

        let (status, preview) = app.call(AUDITOR, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert!(preview["page_count"].as_u64().unwrap() >= 1);
        // Base64 of the first bytes of every PNG.
        assert!(preview["pages"][0].as_str().unwrap().starts_with("iVBORw0KGgo"));

        let request = Request::get(format!("/api/v1/invoices/{id}/pdf"))
            .header(header::AUTHORIZATION, format!("Bearer {}", app.token(ADMIN)))
            .body(Body::empty())
            .unwrap();
        let (_, pdf) = app.send(request).await;
        let pages = konto_core::services::pdf_common::pdf_pictures(&pdf, 3).unwrap();
        assert_eq!(pages.len(), preview["pages"].as_array().unwrap().len());
        assert!(pages[0].starts_with(b"\x89PNG"));
        assert!(konto_core::services::pdf_common::pdf_pictures(b"%PDF-broken", 3).is_err());

        assert_eq!(app.status(EMPLOYEE, Method::GET, &path).await, StatusCode::FORBIDDEN);
        let missing = app.status(ADMIN, Method::GET, "/invoices/none/preview").await;
        assert_eq!(missing, StatusCode::NOT_FOUND);
    });
}

#[test]
fn receipts_may_have_up_to_ten_megabytes() {
    run(|| async {
        let app = app().await;
        let id = app.create(ADMIN, "/expenses", expense()).await;
        let upload = async |size: usize| {
            let head = "--X\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.pdf\"\r\n\
                        Content-Type: application/pdf\r\n\r\n%PDF-";
            let body = [head.as_bytes(), &vec![b' '; size - 5], b"\r\n--X--\r\n"].concat();
            let request = Request::post(format!("/api/v1/expenses/{id}/receipts"))
                .header(header::AUTHORIZATION, format!("Bearer {}", app.token(ADMIN)))
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X")
                .body(Body::from(body))
                .unwrap();
            app.send(request).await.0
        };
        assert_eq!(upload(10 * 1024 * 1024).await, StatusCode::OK);
        assert_eq!(upload(10 * 1024 * 1024 + 1).await, StatusCode::BAD_REQUEST);
    });
}

/// Books with a bank account, and its id with that of a customer.
async fn books_with_bank() -> (App, String, String) {
    let app = app().await;
    app.status(ADMIN, Method::GET, "/settings").await;
    let contact = app
        .create(ADMIN, "/contacts", json!({ "contact_type": "company", "name1": "Example Ltd" }))
        .await;
    let bank = json!({ "name": "Main", "bank_name": "Example Bank", "iban": "CH9300762011623852957",
                       "currency_id": "cur-chf", "account_id": "acct-1020", "is_default": true });
    let bank = app.create(ADMIN, "/bank-accounts", bank).await;
    (app, bank, contact)
}

/// An issued invoice of 100.00.
async fn issued(app: &App, contact: &str) -> String {
    let line = json!({ "description": "Consulting", "quantity": "1", "unit_price": "100.00" });
    let invoice = json!({ "contact_id": contact, "issue_date": "2027-01-10", "currency_id": "cur-chf",
                          "due_date": "2027-02-09", "lines": [line] });
    let id = app.create(ADMIN, "/invoices", invoice).await;
    app.status(ADMIN, Method::POST, &format!("/invoices/{id}/send")).await;
    id
}

#[test]
fn an_invoice_can_be_paid_in_parts() {
    run(|| async {
        let (app, bank, contact) = books_with_bank().await;
        let id = issued(&app, &contact).await;
        let path = format!("/invoices/{id}/payments");
        let payment = |amount: &str| json!({ "amount": amount, "payment_date": "2027-01-20", "bank_account_id": bank });
        for (amount, status) in [("33.30", "partial"), ("33.30", "partial"), ("33.40", "paid")] {
            for wrong in ["100.01", "0", "-1", "abc"] {
                let (code, _) = app.call(ADMIN, Method::POST, &path, Some(payment(wrong))).await;
                assert!(code.is_client_error(), "{wrong}: {code}");
            }
            let payment = payment(amount);
            let (code, answer) = app.call(ADMIN, Method::POST, &path, Some(payment)).await;
            assert!(code.is_success(), "{answer}");
            let (_, invoice) = app.call(ADMIN, Method::GET, &format!("/invoices/{id}"), None).await;
            assert_eq!(invoice["status"], status);
        }
    });
}

#[test]
fn an_invoice_is_settled_only_once() {
    run(|| async {
        let (app, bank, contact) = books_with_bank().await;
        let entries = async || app.call(ADMIN, Method::GET, "/journal?per_page=100", None).await.1["total"].as_u64().unwrap();
        for other in ["payments", "pay", "cancel"] {
            let id = issued(&app, &contact).await;
            let before = entries().await;
            let body = json!({ "amount": "100", "payment_date": "2027-01-20", "bank_account_id": bank });
            let send = |what: &str| {
                let (path, body) = (format!("/invoices/{id}/{what}"), Some(body.clone()));
                let app = &app;
                async move { app.call(ADMIN, Method::POST, &path, body).await.0 }
            };
            let (one, two) = tokio::join!(send("payments"), send(other));
            assert!(one.is_success() != two.is_success(), "{other}: {one} {two}");
            assert_eq!(entries().await, before + 1, "{other}");
        }
    });
}

/// An entity without its table only fails once somebody uses it.
#[test]
fn every_entity_has_its_table() {
    let entities = concat!(env!("CARGO_MANIFEST_DIR"), "/../konto-db/src/entities");
    let names: Vec<String> = std::fs::read_dir(entities)
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .filter_map(|code| Some(code.split_once("table_name = \"")?.1.split_once('"')?.0.to_string()))
        .collect();
    assert!(names.len() > 40);
    run(|| async move {
        let app = app().await;
        let mut missing = vec![];
        for name in names {
            if app.state.db.execute_unprepared(&format!("SELECT 1 FROM \"{name}\" LIMIT 1")).await.is_err() {
                missing.push(name);
            }
        }
        assert!(missing.is_empty(), "no migration creates {missing:?}");
    });
}

#[test]
fn a_booked_expense_keeps_every_receipt() {
    run(|| async {
        let app = app().await;
        app.create_year().await;
        let mut booked = expense();
        booked["expense_date"] = "2031-01-10".into();
        let id = app.create(ADMIN, "/expenses", booked).await;
        let path = format!("/expenses/{id}");
        assert_eq!(app.upload(ADMIN, &format!("{path}/receipt"), "first.pdf").await.0, StatusCode::OK);
        assert_eq!(app.status(ADMIN, Method::POST, &format!("{path}/approve")).await, StatusCode::OK);

        // Neither way of uploading replaces what is there.
        for (kind, file) in [("receipt", "second.pdf"), ("receipts", "../../third.pdf")] {
            assert_eq!(app.upload(ADMIN, &format!("{path}/{kind}"), file).await.0, StatusCode::OK);
        }
        let (_, list) = app.call(ADMIN, Method::GET, &format!("{path}/receipts"), None).await;
        let names: Vec<_> = list.as_array().unwrap().iter().map(|r| r["file_name"].as_str().unwrap()).collect();
        assert_eq!(names, ["first.pdf", "second.pdf", "third.pdf"]);
        assert!(app.status(ADMIN, Method::DELETE, &path).await.is_client_error());
        let (_, list) = app.call(ADMIN, Method::GET, &format!("{path}/receipts"), None).await;
        assert_eq!(list.as_array().unwrap().len(), 3);
    });
}
