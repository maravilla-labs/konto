use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use sea_orm::{ConnectionTrait, Statement};
use serde_json::{json, Value};

use crate::harness::*;

const G: Method = Method::GET;
const P: Method = Method::POST;
const U: Method = Method::PUT;

// Published example IBANs.
const APPROVED: &str = "CH9300762011623852957";
const OTHER: &str = "DE89370400440532013000";

/// Company, bank account and a supplier with the approved IBAN.
async fn books(app: &App) -> (String, String) {
    app.status(ADMIN, G, "/settings").await;
    let company = "UPDATE company_settings SET legal_name = 'Muster GmbH', street = 'Musterweg 1', \
                   postal_code = '3000', city = 'Bern'";
    app.state.db.execute_unprepared(company).await.unwrap();
    let bank = json!({ "name": "Main", "bank_name": "Musterbank", "iban": APPROVED, "is_default": true });
    let bank = app.create(ADMIN, "/bank-accounts", bank).await;
    (bank, app.create(ADMIN, "/contacts", supplier(APPROVED)).await)
}

fn supplier(iban: &str) -> Value {
    json!({ "contact_type": "supplier", "name1": "Holz AG", "city": "Bern", "country": "CH", "iban": iban })
}

async fn approved_bill(app: &App, contact: &str) -> String {
    let mut bill = expense();
    bill["contact_id"] = json!(contact);
    let id = app.create(ACCOUNTANT, "/expenses", bill).await;
    let path = format!("/expenses/{id}/approve");
    let (_, shown) = app.call(ACCOUNTANT, G, &format!("/expenses/{id}"), None).await;
    let seen = json!({ "pay_to_iban": shown["pay_to_iban"] });
    let (status, answer) = app.call(ACCOUNTANT, P, &path, Some(seen)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    id
}

async fn open(app: &App, id: &str) -> Value {
    let (_, list) = app.call(ACCOUNTANT, G, "/expense-payments", None).await;
    list.as_array().unwrap().iter().find(|p| p["expense_id"] == id).unwrap().clone()
}

async fn export(app: &App, bank: &str, id: &str, extra: Value) -> (StatusCode, Value) {
    let mut body = json!({ "expense_ids": [id], "bank_account_id": bank,
                           "execution_date": chrono::Local::now().date_naive().to_string() });
    body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    app.call(ACCOUNTANT, P, "/expense-payments/export", Some(body)).await
}

/// Old and new values of the latest audit entry.
async fn audit(app: &App, action: &str, entity: &str) -> (String, String) {
    let sql = format!(
        "SELECT coalesce(old_values, '') AS o, coalesce(new_values, '') AS n FROM audit_log \
         WHERE action = '{action}' AND entity_type = '{entity}' ORDER BY rowid DESC LIMIT 1"
    );
    let db = &app.state.db;
    let row = db.query_one(Statement::from_string(db.get_database_backend(), sql)).await;
    let row = row.unwrap().unwrap();
    (row.try_get("", "o").unwrap(), row.try_get("", "n").unwrap())
}

#[test]
fn an_iban_changed_after_approval_needs_its_own_confirmation() {
    run(|| async {
        let app = app().await;
        let (bank, contact) = books(&app).await;
        let id = approved_bill(&app, &contact).await;
        assert!(audit(&app, "approve", "expense").await.1.contains(APPROVED));
        let row = open(&app, &id).await;
        assert_eq!((&row["approved_iban"], &row["iban_changed"]), (&json!(APPROVED), &json!(false)));
        assert_eq!(export(&app, &bank, &id, json!({})).await.0, StatusCode::OK);

        // Changed on the contact.
        let path = format!("/contacts/{contact}");
        assert_eq!(app.call(ACCOUNTANT, U, &path, Some(supplier(OTHER))).await.0, StatusCode::OK);
        let (old, new) = audit(&app, "update", "contact").await;
        assert!(old.contains(APPROVED) && new.contains(OTHER), "{old} {new}");
        let row = open(&app, &id).await;
        assert_eq!((&row["iban"], &row["approved_iban"]), (&json!(OTHER), &json!(APPROVED)));
        assert_eq!(row["iban_changed"], json!(true));

        // Confirming the repetition does not confirm the IBAN, nor the other way
        // round, and only the IBAN that is paid now can be confirmed.
        let ibans = |iban: &str| json!({ &id: iban });
        for extra in [
            json!({ "repeat_confirmed": true }),
            json!({ "repeat_confirmed": true, "confirmed_ibans": ibans(APPROVED) }),
        ] {
            let (status, answer) = export(&app, &bank, &id, extra).await;
            assert_eq!(status, StatusCode::CONFLICT);
            let message = answer["message"].as_str().unwrap();
            assert!(message.contains(APPROVED) && message.contains(OTHER), "{message}");
        }
        let (status, answer) = export(&app, &bank, &id, json!({ "confirmed_ibans": ibans(OTHER) })).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(answer["message"].as_str().unwrap().contains("earlier payment file"), "{answer}");
        let both = json!({ "repeat_confirmed": true, "confirmed_ibans": ibans(OTHER) });
        assert_eq!(export(&app, &bank, &id, both).await.0, StatusCode::OK);
        let (old, new) = audit(&app, "confirm_changed_iban", "expense").await;
        assert!(old.contains(APPROVED) && new.contains(OTHER), "{old} {new}");
    });
}

#[test]
fn a_bill_changed_or_approved_without_iban_is_held_back_too() {
    run(|| async {
        let app = app().await;
        let (bank, contact) = books(&app).await;
        let id = approved_bill(&app, &contact).await;
        let path = format!("/expenses/{id}/payment-details");
        let details = |iban: &str, reference: &str| {
            Some(json!({ "payee_iban": iban, "payment_reference": reference }))
        };
        app.call(ACCOUNTANT, U, &path, details(APPROVED, "Bill 1")).await;
        assert_eq!(open(&app, &id).await["iban_changed"], json!(false), "same account");
        assert_eq!(app.call(ACCOUNTANT, U, &path, details(OTHER, "Bill 2")).await.0, StatusCode::OK);
        let (old, new) = audit(&app, "update_payment_details", "expense").await;
        assert!(old.contains(APPROVED) && old.contains("Bill 1"), "{old}");
        assert!(new.contains(OTHER) && new.contains("Bill 2"), "{new}");
        assert_eq!(export(&app, &bank, &id, json!({})).await.0, StatusCode::CONFLICT);

        // Also how an expense approved before the migration looks.
        let new_contact = app.create(ADMIN, "/contacts", supplier("")).await;
        let id = approved_bill(&app, &new_contact).await;
        assert_eq!(open(&app, &id).await["problem"], json!("iban_missing"));
        app.call(ACCOUNTANT, U, &format!("/contacts/{new_contact}"), Some(supplier(APPROVED))).await;
        let row = open(&app, &id).await;
        assert_eq!((&row["approved_iban"], &row["iban_changed"]), (&Value::Null, &json!(true)));
        assert_eq!(export(&app, &bank, &id, json!({})).await.0, StatusCode::CONFLICT);
        let confirmed = json!({ "confirmed_ibans": { &id: APPROVED } });
        assert_eq!(export(&app, &bank, &id, confirmed).await.0, StatusCode::OK);
    });
}

#[test]
fn editing_an_expense_logs_the_old_iban_and_the_type_is_returned() {
    run(|| async {
        let app = app().await;
        let mut bill = expense();
        bill["payee_iban"] = json!(APPROVED);
        let id = app.create(ACCOUNTANT, "/expenses", bill.clone()).await;
        bill["payee_iban"] = json!(OTHER);
        bill["payment_reference"] = json!("Bill 7");
        assert_eq!(app.call(ACCOUNTANT, U, &format!("/expenses/{id}"), Some(bill)).await.0, StatusCode::OK);
        let (old, new) = audit(&app, "update", "expense").await;
        assert!(old.contains(APPROVED) && new.contains(OTHER) && new.contains("Bill 7"), "{old} {new}");

        let report = app.create(ACCOUNTANT, "/expenses", expense()).await;
        let sql = format!("UPDATE expenses SET expense_type = 'report' WHERE id = '{report}'");
        app.state.db.execute_unprepared(&sql).await.unwrap();
        let (_, list) = app.call(ACCOUNTANT, G, "/expenses", None).await;
        for e in list["data"].as_array().unwrap() {
            let expected = if e["id"] == json!(report) { "report" } else { "single" };
            assert_eq!(e["expense_type"], json!(expected));
        }
    });
}

#[test]
fn every_list_exports_as_csv() {
    run(|| async {
        let app = app().await;
        let (bank, contact) = books(&app).await;
        let (_, accounts) = app.call(ADMIN, G, "/accounts", None).await;
        let accounts = accounts.as_array().or_else(|| accounts["data"].as_array()).unwrap().clone();
        let account = |number: i64| {
            accounts.iter().find(|a| a["number"] == json!(number)).unwrap()["id"].clone()
        };
        let lines = json!([{ "description": "Work", "quantity": "1", "unit_price": "100",
                             "account_id": account(3400) }]);
        let invoice = json!({ "contact_id": contact, "issue_date": "2027-01-05", "due_date": "2027-02-05",
                              "frequency": "monthly", "next_run_date": "2027-02-01", "lines": lines });
        app.create(ADMIN, "/invoices", invoice.clone()).await;
        app.create(ADMIN, "/credit-notes", invoice.clone()).await;
        app.create(ADMIN, "/recurring-invoices", invoice).await;
        let id = approved_bill(&app, &contact).await;
        let transaction = format!(
            "INSERT INTO bank_transactions (id, bank_account_id, transaction_date, value_date, amount, \
             description, status, created_at) VALUES ('t', '{bank}', '2027-01-05', '2027-01-05', 12.5, \
             'Payment', 'unmatched', '2027-01-05 00:00:00')"
        );
        app.state.db.execute_unprepared(&transaction).await.unwrap();

        for (path, header_part, content) in [
            ("invoices", "invoice_number", "2027-02-05"),
            ("contacts", "name1", "Holz AG"),
            ("journal", "reference", "Expense "),
            ("credit-notes", "credit_note_number", "2027-01-05"),
            ("recurring-invoices", "template_data", "monthly"),
            ("bank-transactions", "counterparty_iban", "12.5"),
            ("expenses", "expense_type", &id),
        ] {
            let request = Request::get(format!("/api/v1/{path}?format=csv"))
                .header(header::AUTHORIZATION, format!("Bearer {}", app.token(ACCOUNTANT)))
                .body(Body::empty())
                .unwrap();
            let (status, bytes) = app.send(request).await;
            let csv = String::from_utf8(bytes).unwrap();
            assert_eq!(status, StatusCode::OK, "{path}: {csv}");
            let (first, rows) = csv.split_once('\n').unwrap();
            assert!(first.contains(header_part) && rows.contains(content), "{path}: {csv}");
        }
    });
}

#[test]
fn approving_needs_the_iban_that_applies_now() {
    run(|| async {
        let app = app().await;
        let (_, contact) = books(&app).await;
        let mut bill = expense();
        bill["contact_id"] = json!(contact);
        let id = app.create(ACCOUNTANT, "/expenses", bill).await;
        let path = format!("/expenses/{id}/approve");
        for seen in [None, Some(json!({ "pay_to_iban": OTHER }))] {
            assert_eq!(app.call(ACCOUNTANT, P, &path, seen).await.0, StatusCode::CONFLICT);
        }
        // Nothing was booked, so approving with the right one still works.
        let seen = json!({ "pay_to_iban": APPROVED });
        assert_eq!(app.call(ACCOUNTANT, P, &path, Some(seen)).await.0, StatusCode::OK);
    });
}

#[test]
fn an_expense_is_paid_only_once() {
    run(|| async {
        let app = app().await;
        let (_, contact) = books(&app).await;
        let entries = async || app.call(ADMIN, G, "/journal?per_page=100", None).await.1["total"].as_u64().unwrap();
        for other in ["pay", "cancel"] {
            let id = approved_bill(&app, &contact).await;
            let before = entries().await;
            let send = |what: &str| {
                let path = format!("/expenses/{id}/{what}");
                let app = &app;
                async move { app.call(ADMIN, P, &path, Some(json!({ "payment_account_id": "acct-1020" }))).await.0 }
            };
            let (one, two) = tokio::join!(send("pay"), send(other));
            assert!(one.is_success() != two.is_success(), "{other}: {one} {two}");
            assert_eq!(entries().await, before + 1, "{other}");
        }
    });
}

#[test]
fn a_corrected_bill_is_not_put_into_a_second_payment_file() {
    run(|| async {
        let app = app().await;
        let (bank, contact) = books(&app).await;
        let id = approved_bill(&app, &contact).await;
        assert_eq!(export(&app, &bank, &id, json!({})).await.0, StatusCode::OK);
        let year = chrono::Datelike::year(&chrono::Local::now());
        app.call(ADMIN, P, "/fiscal-years", Some(json!({ "name": year.to_string(),
            "start_date": format!("{year}-01-01"), "end_date": format!("{year}-12-31") }))).await;
        let path = format!("/expenses/{id}/correction");
        let body = json!({ "amount": "77.70", "vat_return_filed": false });
        let (status, preview) = app.call(ADMIN, P, &format!("{path}/preview"), Some(body.clone())).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert!(preview["warnings"].to_string().contains("payment_file"), "{preview}");
        let (status, answer) = app.call(ADMIN, P, &path, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let (status, answer) = export(&app, &bank, &id, json!({})).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert!(answer["message"].as_str().unwrap().contains("earlier payment file"), "{answer}");
    });
}
