//! "Correct" for approved and paid expenses. After each step the books balance
//! and the VAT return claims the right input VAT in total.

use axum::http::Method;
use chrono::{Datelike, Local};
use konto_db::entities::{journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, EntityTrait};
use serde_json::{json, Value};

use crate::bank::Bank;
use crate::camt::line;
use crate::harness::*;

pub(super) async fn post(bank: &Bank, path: &str, body: Value) -> Value {
    let (status, answer) = bank.app.call(ADMIN, Method::POST, path, Some(body)).await;
    assert!(status.is_success(), "{path}: {answer}");
    answer
}

pub(super) async fn refused(bank: &Bank, path: &str, body: Value) -> String {
    let (status, answer) = bank.app.call(ADMIN, Method::POST, path, Some(body)).await;
    assert!(status.is_client_error(), "{path}: {answer}");
    answer.to_string()
}

/// An approved expense with the total recorded as if it were without VAT.
pub(super) async fn expense(bank: &Bank, amount: &str, date: &str) -> String {
    let body = json!({ "description": "Paper", "amount": amount, "currency_id": "cur-chf",
        "vat_rate_id": "vat-vm81", "expense_date": date });
    let made = bank.app.create(ADMIN, "/expenses", body).await;
    post(bank, &format!("/expenses/{made}/approve"), json!({})).await;
    made
}

/// Balanced books, and the input VAT the returns of these two years claim.
pub(super) async fn input_vat(bank: &Bank) -> Decimal {
    let db = &bank.app.state.db;
    let posted = journal_entry::Entity::find().all(db).await.unwrap();
    let lines = journal_line::Entity::find().all(db).await.unwrap();
    let sum: Decimal = lines.iter()
        .filter(|l| posted.iter().any(|e| e.id == l.journal_entry_id && e.status == "posted"))
        .map(|l| l.debit_amount - l.credit_amount).sum();
    assert_eq!(sum.round_dp(2), Decimal::ZERO, "trial balance");
    let year = Local::now().year();
    let path = format!("/reports/vat?from_date={}-01-01&to_date={year}-12-31", year - 1);
    let (_, report) = bank.app.call(ADMIN, Method::GET, &path, None).await;
    report["total_input_vat"].as_str().unwrap().parse::<Decimal>().unwrap().round_dp(2)
}

pub(super) fn dec(text: &str) -> Decimal {
    text.parse().unwrap()
}

pub(super) async fn open(bank: &Bank, expense: &str) -> Decimal {
    let (_, history) = bank.app.call(ADMIN, Method::GET, &format!("/expenses/{expense}/corrections"), None).await;
    dec(history["open_difference"].as_str().unwrap())
}

pub(super) async fn books() -> (Bank, String) {
    let bank = Bank::open().await;
    let year = Local::now().year();
    let mut last = String::new();
    for y in [year - 1, year] {
        let body = json!({ "name": y.to_string(), "start_date": format!("{y}-01-01"), "end_date": format!("{y}-12-31") });
        let made = bank.app.create(ADMIN, "/fiscal-years", body).await;
        if y < year {
            last = made;
        }
    }
    (bank, last)
}

#[test]
fn an_approved_expense_is_corrected_twice() {
    run(|| async {
        let (bank, _) = books().await;
        let today = Local::now().date_naive().to_string();
        let made = expense(&bank, "108.10", &today).await;
        assert_eq!(input_vat(&bank).await, dec("8.76"));
        let path = format!("/expenses/{made}/correction");

        // The receipt total was 108.10: shown first, nothing booked.
        let body = json!({ "amount": "108.10" });
        let preview = post(&bank, &format!("{path}/preview"), body.clone()).await;
        let new = |field: &str| dec(preview["new"][field].as_str().unwrap());
        assert_eq!((new("total"), new("amount")), (dec("108.1"), dec("100")), "{preview}");
        assert_eq!(preview["entries"].as_array().unwrap().len(), 2, "{preview}");
        assert_eq!(input_vat(&bank).await, dec("8.76"));

        let done = post(&bank, &path, body).await;
        assert_eq!(dec(done["total"].as_str().unwrap()), dec("108.1"));
        assert_eq!(input_vat(&bank).await, dec("8.1"));
        assert_eq!(bank.balance("2000").await, dec("-108.1"));
        assert_eq!(bank.balance("1170").await, dec("8.1"));

        // Again: no VAT after all, and the total stays.
        post(&bank, &path, json!({ "vat_rate_id": null })).await;
        assert_eq!(input_vat(&bank).await, dec("0"));
        assert_eq!(bank.balance("2000").await, dec("-108.1"));

        post(&bank, &format!("/expenses/{made}/cancel"), json!({})).await;
        assert_eq!(bank.balance("2000").await, dec("0"));
        assert_eq!(input_vat(&bank).await, dec("0"));
    });
}

#[test]
fn a_paid_expense_keeps_or_corrects_the_payment() {
    run(|| async {
        let (bank, _) = books().await;
        let today = Local::now().date_naive().to_string();
        let money = bank.ledger("1020").await;
        let pay = json!({ "payment_account_id": money, "payment_date": today });

        // The bank paid 108.10, Konto had 116.86.
        let wrong = expense(&bank, "108.10", &today).await;
        post(&bank, &format!("/expenses/{wrong}/pay"), pay.clone()).await;
        let path = format!("/expenses/{wrong}/correction");
        let why = refused(&bank, &path, json!({ "amount": "108.10" })).await;
        assert!(why.contains("bank paid"), "{why}");
        post(&bank, &path, json!({ "amount": "108.10", "bank_paid_new_total": true })).await;
        assert_eq!((bank.balance("1020").await, bank.balance("2000").await), (dec("-108.1"), dec("0")));
        assert_eq!(open(&bank, &wrong).await, dec("0"));

        // Really too much was paid: the supplier owes it.
        let much = expense(&bank, "100", &today).await;
        post(&bank, &format!("/expenses/{much}/pay"), pay.clone()).await;
        let path = format!("/expenses/{much}/correction");
        post(&bank, &path, json!({ "amount": "54.05", "bank_paid_new_total": false })).await;
        assert_eq!(open(&bank, &much).await, dec("-54.05"));
        assert_eq!(bank.balance("2000").await, dec("54.05"));
        // And is settled when the money comes back.
        post(&bank, &format!("/expenses/{much}/pay"), pay.clone()).await;
        assert_eq!((open(&bank, &much).await, bank.balance("2000").await), (dec("0"), dec("0")));
        assert_eq!(bank.balance("1020").await, dec("-162.15"));
        assert_eq!(input_vat(&bank).await, dec("12.15"));
    });
}

#[test]
fn a_matched_bank_line_decides() {
    run(|| async {
        let (bank, _) = books().await;
        let today = Local::now().date_naive().to_string();
        let made = expense(&bank, "100", &today).await;
        bank.import(&[line(&today, "-108.10", "Muster AG", "", "Paper"), line(&today, "-10.00", "Muster AG", "", "Rest")]).await;
        let first = bank.transaction("-108.10").await;
        let matched = |target: &str| json!({ "parts": [{ "target_type": "expense", "target_id": target }] });
        post(&bank, &format!("/bank-transactions/{first}/match"), matched(&made)).await;

        // 118.10 was due: 10.00 stay open and the payment stays as it was.
        let preview = post(&bank, &format!("/expenses/{made}/correction/preview"), json!({ "amount": "118.10" })).await;
        assert_eq!(preview["bank_matched"], true, "{preview}");
        post(&bank, &format!("/expenses/{made}/correction"), json!({ "amount": "118.10" })).await;
        assert_eq!((open(&bank, &made).await, bank.balance("2000").await), (dec("10"), dec("-10")));
        assert_eq!(bank.balance("1020").await, dec("-108.1"));

        // Never in a payment file again.
        let (_, list) = bank.app.call(ADMIN, Method::GET, "/expense-payments", None).await;
        assert!(!list.to_string().contains(&made), "{list}");

        let second = bank.transaction("-10.00").await;
        post(&bank, &format!("/bank-transactions/{second}/match"), matched(&made)).await;
        assert_eq!((open(&bank, &made).await, bank.balance("2000").await), (dec("0"), dec("0")));

        // The first match cannot go while the second stands.
        let why = refused(&bank, &format!("/bank-transactions/{first}/undo"), json!({})).await;
        assert!(why.contains("difference"), "{why}");
        post(&bank, &format!("/bank-transactions/{second}/undo"), json!({})).await;
        assert_eq!(open(&bank, &made).await, dec("10"));
        post(&bank, &format!("/bank-transactions/{first}/undo"), json!({})).await;
        assert_eq!(open(&bank, &made).await, dec("0"));
        assert_eq!((bank.balance("1020").await, bank.balance("2000").await), (dec("0"), dec("-118.1")));
        input_vat(&bank).await;
    });
}

#[test]
fn closed_years_and_handed_in_returns_stay() {
    run(|| async {
        let (bank, last_year) = books().await;
        let year = Local::now().year();
        let today = Local::now().date_naive().to_string();
        let old = format!("{}-02-01", year - 1);
        let filed = expense(&bank, "108.10", &old).await;
        let closed = expense(&bank, "216.20", &old).await;
        let path = format!("/expenses/{filed}/correction");

        let why = refused(&bank, &path, json!({ "amount": "108.10" })).await;
        assert!(why.contains("handed in"), "{why}");
        let preview = post(&bank, &format!("{path}/preview"), json!({ "amount": "108.10", "vat_return_filed": true })).await;
        assert_eq!(preview["entries"][0]["date"], today, "{preview}");
        assert_eq!(preview["warnings"], json!(["date_vat_filed"]), "{preview}");

        post(&bank, &format!("/fiscal-years/{last_year}/close"), json!({})).await;
        let preview = post(&bank, &format!("/expenses/{closed}/correction/preview"),
            json!({ "amount": "216.20", "vat_return_filed": false })).await;
        assert_eq!(preview["entries"][1]["date"], today, "{preview}");
        assert_eq!(preview["warnings"], json!(["date_year_closed"]), "{preview}");
        post(&bank, &format!("/expenses/{closed}/correction"), json!({ "amount": "216.20", "vat_return_filed": false })).await;
        post(&bank, &path, json!({ "amount": "108.10", "vat_return_filed": true })).await;
        // The handed-in correction is in no figure of the current return: 8.76
        // declared before, and 16.20 of the other one.
        assert_eq!(input_vat(&bank).await, dec("24.96"));
    });
}

#[test]
fn a_foreign_bill_keeps_its_booked_rate() {
    run(|| async {
        let (bank, _) = books().await;
        let today = Local::now().date_naive().to_string();
        let euro = json!({ "from_currency_id": "cur-eur", "to_currency_id": "cur-chf", "rate": "0.9", "valid_date": today });
        bank.app.create(ADMIN, "/exchange-rates", euro).await;
        let body = json!({ "description": "Hosting", "amount": "100", "currency_id": "cur-eur", "expense_date": today });
        let made = bank.app.create(ADMIN, "/expenses", body).await;
        post(&bank, &format!("/expenses/{made}/approve"), json!({})).await;
        let money = bank.ledger("1020").await;
        let pay = json!({ "payment_account_id": money, "payment_date": today, "actual_base_amount": "92.00" });
        post(&bank, &format!("/expenses/{made}/pay"), pay).await;

        // The bill was 110.00; the bank took 92.00 either way.
        post(&bank, &format!("/expenses/{made}/correction"), json!({ "amount": "110", "bank_paid_new_total": true })).await;
        assert_eq!((bank.balance("1020").await, bank.balance("2000").await), (dec("-92"), dec("0")));
        assert_eq!(bank.balance("4400").await, dec("99"));
        input_vat(&bank).await;
    });
}

#[test]
fn an_assistant_corrects_after_a_preview() {
    run(|| async {
        let (bank, _) = books().await;
        let today = Local::now().date_naive().to_string();
        let made = expense(&bank, "108.10", &today).await;
        // What is entered after the update is not listed.
        let found = bank.me.ok("read_action", json!({ "action": "list_expenses_to_check" })).await;
        assert!(!found.to_string().contains(&made), "{found}");
        let later = "UPDATE seaql_migrations SET applied_at = applied_at + 60 WHERE version LIKE '%expense_corrections'";
        bank.app.state.db.execute_unprepared(later).await.unwrap();
        let found = bank.me.ok("read_action", json!({ "action": "list_expenses_to_check" })).await;
        assert!(found.to_string().contains(&made), "{found}");
        let mut arguments = json!({ "expense_id": made, "amount": "108.10" });
        let preview = bank.me.ok("preview_expense_correction", arguments.clone()).await;
        assert_eq!(preview["difference"], "-8.76", "{preview}");
        arguments["total"] = json!("116.86");
        arguments["new_total"] = json!("100");
        let why = bank.me.refused("correct_expense", arguments.clone()).await;
        assert!(why.contains("new_total"), "{why}");
        arguments["new_total"] = json!("108.10");
        bank.me.ok("correct_expense", arguments).await;
        assert_eq!(input_vat(&bank).await, dec("8.1"));
        let found = bank.me.ok("read_action", json!({ "action": "list_expenses_to_check" })).await;
        assert!(!found.to_string().contains(&made), "{found}");
        // The audit log tells which changes came through an assistant.
        let sql = "SELECT count(*) AS n FROM audit_log WHERE action LIKE '%(assistant)' AND entity_type LIKE 'expense%'";
        let db = &bank.app.state.db;
        let query = sea_orm::Statement::from_string(db.get_database_backend(), sql);
        let row = db.query_one(query).await.unwrap().unwrap();
        assert_eq!(row.try_get::<i64>("", "n").unwrap(), 1);
    });
}
