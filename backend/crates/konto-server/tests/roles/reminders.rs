//! Payment reminders for invoices that are overdue.

use std::sync::{Arc, Mutex};

use axum::http::Method;
use konto_core::services::scheduler_service::SchedulerService;
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::harness::*;

type Lines = Arc<Mutex<String>>;

/// A mail server on this computer that accepts everything.
async fn mail_server() -> (u16, Lines) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Lines::default();
    let text = seen.clone();
    tokio::spawn(async move {
        loop {
            let mut stream = BufReader::new(listener.accept().await.unwrap().0);
            stream.write_all(b"220 test\r\n").await.unwrap();
            let (mut line, mut data) = (String::new(), false);
            while { line.clear(); stream.read_line(&mut line).await.unwrap_or(0) > 0 } {
                if data {
                    text.lock().unwrap().push_str(&line);
                }
                let answer = match line.trim_end() {
                    "." => { data = false; "250 ok\r\n" }
                    _ if data => continue,
                    "DATA" => { data = true; "354 go\r\n" }
                    _ => "250 ok\r\n",
                };
                if stream.write_all(answer.as_bytes()).await.is_err() { break }
            }
        }
    });
    (port, seen)
}

async fn overdue(app: &App, contact: Value) -> String {
    let contact = app.create(ADMIN, "/contacts", contact).await;
    let line = json!({ "description": "Consulting", "quantity": "1", "unit_price": "100.00" });
    let invoice = json!({ "contact_id": contact, "issue_date": "2026-01-10", "currency_id": "cur-chf",
                          "due_date": "2026-02-09", "lines": [line] });
    let id = app.create(ADMIN, "/invoices", invoice).await;
    app.status(ADMIN, Method::POST, &format!("/invoices/{id}/send")).await;
    id
}

async fn history(app: &App, invoice: &str) -> Vec<Value> {
    let (_, list) = app.call(ADMIN, Method::GET, &format!("/invoices/{invoice}/dunning"), None).await;
    list.as_array().unwrap_or_else(|| panic!("{list}")).clone()
}

async fn run_reminders(app: &App) -> u64 {
    let (status, answer) = app.call(ADMIN, Method::POST, "/dunning/run", None).await;
    assert!(status.is_success(), "{answer}");
    answer["reminders_sent"].as_u64().unwrap()
}

#[test]
fn overdue_invoices_are_reminded_one_level_after_the_other() {
    run(|| async {
        let app = app().await;
        app.status(ADMIN, Method::GET, "/settings").await;
        let contact = json!({ "contact_type": "company", "name1": "Example Ltd", "email": "pay@example.com" });
        let id = overdue(&app, contact).await;
        SchedulerService::check_overdue(&app.state.db).await.unwrap();
        let (_, invoice) = app.call(ADMIN, Method::GET, &format!("/invoices/{id}"), None).await;
        assert_eq!(invoice["status"], "overdue");

        // Without a way to send, nothing is noted and it is tried again.
        assert_eq!(run_reminders(&app).await, 0);
        assert!(history(&app, &id).await.is_empty());

        let (port, seen) = mail_server().await;
        let mail = json!({ "provider": "smtp", "smtp_host": "127.0.0.1", "smtp_port": port, "smtp_encryption": "none",
                           "from_email": "books@example.com", "from_name": "Books", "is_active": true });
        let (status, answer) = app.call(ADMIN, Method::PUT, "/settings/email", Some(mail)).await;
        assert!(status.is_success(), "{answer}");

        // Months overdue, and still the first reminder comes first.
        assert_eq!(run_reminders(&app).await, 1);
        assert_eq!(run_reminders(&app).await, 0);
        let first = history(&app, &id).await;
        assert_eq!((first.len(), &first[0]["level_number"]), (1, &json!(1)), "{first:?}");
        assert!(seen.lock().unwrap().contains("CHF 100.00"), "{}", seen.lock().unwrap());
        // No fee yet, so nothing is added to the text.
        assert!(!seen.lock().unwrap().contains("Total to pay"));

        app.state.db.execute_unprepared("UPDATE dunning_entries SET sent_at = '2026-03-01 08:00:00'").await.unwrap();
        assert_eq!(run_reminders(&app).await, 1);
        let second = history(&app, &id).await;
        assert!(second.iter().any(|e| e["level_number"] == 2), "{second:?}");

        // A part payment leaves the rest to be reminded of.
        let bank = json!({ "name": "Main", "bank_name": "Example Bank", "iban": "CH9300762011623852957",
                           "currency_id": "cur-chf", "account_id": "acct-1020", "is_default": true });
        let bank = app.create(ADMIN, "/bank-accounts", bank).await;
        let payment = json!({ "amount": "40", "payment_date": "2026-03-02", "bank_account_id": bank });
        let (status, answer) = app.call(ADMIN, Method::POST, &format!("/invoices/{id}/payments"), Some(payment)).await;
        assert!(status.is_success(), "{answer}");
        app.state.db.execute_unprepared("UPDATE dunning_entries SET sent_at = '2026-03-01 08:00:00'").await.unwrap();
        seen.lock().unwrap().clear();
        assert_eq!(run_reminders(&app).await, 1);
        assert!(seen.lock().unwrap().contains("CHF 60.00"), "{}", seen.lock().unwrap());
        // Open amount, fees (10 of level 2, 20 of level 3) and what both make.
        let mail = seen.lock().unwrap().clone();
        for part in ["Open invoice amount: CHF 60.00", "Reminder fee: CHF 30.00", "Total to pay: CHF 90.00"] {
            assert!(mail.contains(part), "{mail}");
        }
        assert_eq!(history(&app, &id).await.len(), 3);
    });
}

#[test]
fn a_reminder_that_cannot_be_sent_costs_nothing() {
    run(|| async {
        let app = app().await;
        app.status(ADMIN, Method::GET, "/settings").await;
        let id = overdue(&app, json!({ "contact_type": "company", "name1": "Example Ltd" })).await;
        SchedulerService::check_overdue(&app.state.db).await.unwrap();
        let (_, levels) = app.call(ADMIN, Method::GET, "/dunning/levels", None).await;
        let second = levels.as_array().unwrap().iter().find(|l| l["level"] == 2).unwrap()["id"].clone();
        let path = format!("/invoices/{id}/dunning");
        let entries = async || app.call(ADMIN, Method::GET, "/journal?per_page=100", None).await.1["total"].clone();
        let before = entries().await;

        let send = json!({ "dunning_level_id": second, "send_email": true });
        let (status, answer) = app.call(ADMIN, Method::POST, &path, Some(send)).await;
        assert!(status.is_client_error() && answer["error"] == "mail_no_address", "{status} {answer}");
        assert_eq!((history(&app, &id).await.len(), entries().await), (0, before));

        // By letter: noted, and the fee is booked.
        let note = json!({ "dunning_level_id": second, "send_email": false });
        let (status, answer) = app.call(ADMIN, Method::POST, &path, Some(note)).await;
        assert!(status.is_success() && answer["email_sent"] == false, "{answer}");
        assert!(answer["journal_entry_id"].is_string(), "{answer}");
    });
}
