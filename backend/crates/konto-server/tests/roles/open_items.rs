//! Credit notes, reminder fees and what is still open after them.

use axum::http::Method;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};

use crate::bank::Bank;
use crate::camt::line;
use crate::harness::*;

async fn call(bank: &Bank, method: Method, path: &str, body: Option<Value>) -> Value {
    let (status, answer) = bank.app.call(ADMIN, method, path, body).await;
    assert!(status.is_success(), "{path}: {answer}");
    answer
}

async fn post(bank: &Bank, path: &str, body: Value) -> Value {
    call(bank, Method::POST, path, Some(body)).await
}

async fn balance(bank: &Bank, invoice: &str, field: &str) -> Decimal {
    let found = call(bank, Method::GET, &format!("/invoices/{invoice}/balance"), None).await;
    found[field].as_str().unwrap().parse().unwrap()
}

fn dec(text: &str) -> Decimal {
    text.parse().unwrap()
}

async fn credit_note(bank: &Bank, invoice: &str, amount: &str) -> String {
    let lines = json!([{ "description": "Back", "quantity": "1", "unit_price": amount, "account_id": bank.ledger("3400").await }]);
    let body = json!({ "contact_id": bank.customer, "invoice_id": invoice, "issue_date": "2031-02-10", "lines": lines });
    let note = bank.app.create(ADMIN, "/credit-notes", body).await;
    post(bank, &format!("/credit-notes/{note}/issue"), json!({})).await;
    note
}

/// A level 2 reminder, which has a fee, sent without email.
async fn remind(bank: &Bank, invoice: &str) {
    let levels = call(bank, Method::GET, "/dunning/levels", None).await;
    let level = levels.as_array().unwrap().iter().find(|l| l["level"] == 2).unwrap()["id"].clone();
    post(bank, &format!("/invoices/{invoice}/dunning"), json!({ "dunning_level_id": level, "send_email": false })).await;
}

#[test]
fn a_credit_note_lowers_what_is_open() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        credit_note(&bank, &invoice, "30").await;
        assert_eq!(balance(&bank, &invoice, "open").await, dec("70"));
        let rest = credit_note(&bank, &invoice, "70").await;
        assert_eq!(balance(&bank, &invoice, "open").await, dec("0"));
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "credited");
        bank.expect(&[("1100", 0)]).await;
        post(&bank, &format!("/credit-notes/{rest}/cancel"), json!({})).await;
        assert_eq!((balance(&bank, &invoice, "open").await, bank.status(&format!("/invoices/{invoice}")).await != "credited"), (dec("70"), true));

        // More than is open after a payment is the customer's money.
        let money = json!({ "amount": "70", "payment_date": "2031-02-11", "bank_account_id": bank.account });
        post(&bank, &format!("/invoices/{invoice}/payments"), money).await;
        credit_note(&bank, &invoice, "10").await;
        assert_eq!(balance(&bank, &invoice, "customer_credit").await, dec("10"));
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "credited");
    });
}

#[test]
fn a_fee_is_an_open_item_of_its_own() {
    run(|| async {
        let bank = Bank::open().await;
        // Fees are booked on the day of the reminder.
        let year = chrono::Local::now().format("%Y").to_string();
        let body = json!({ "name": year, "start_date": format!("{year}-01-01"), "end_date": format!("{year}-12-31") });
        bank.app.create(ADMIN, "/fiscal-years", body).await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        remind(&bank, &invoice).await;
        assert_eq!((balance(&bank, &invoice, "open").await, balance(&bank, &invoice, "fee_open").await), (dec("100"), dec("10")));
        bank.expect(&[("1100", 110), ("3680", -10)]).await;

        // The invoice amount alone pays the invoice; the fee stays.
        let pay = |amount: &str| json!({ "amount": amount, "payment_date": "2031-02-11", "bank_account_id": bank.account });
        post(&bank, &format!("/invoices/{invoice}/payments"), pay("100")).await;
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "paid");
        assert_eq!(balance(&bank, &invoice, "fee_open").await, dec("10"));
        post(&bank, &format!("/invoices/{invoice}/waive-fees"), json!({})).await;
        assert_eq!(balance(&bank, &invoice, "fee_open").await, dec("0"));
        bank.expect(&[("1100", 0), ("3680", 0), ("1020", 100)]).await;

        // One bank line can pay both.
        let (other, number) = bank.invoice(&bank.customer, "200").await;
        remind(&bank, &other).await;
        bank.import(&[line("2031-02-12", "210.00", "Example GmbH", "", &number)]).await;
        let tx = bank.transaction("210.00").await;
        // While it is unmatched, no further reminder goes out.
        let pending = call(&bank, Method::GET, "/dunning/pending", None).await;
        assert_eq!(pending["confirmed"], false, "{pending}");
        post(&bank, &format!("/bank-transactions/{tx}/match"), json!({ "parts": [{ "target_type": "invoice", "target_id": other }] })).await;
        assert_eq!((balance(&bank, &other, "open").await, balance(&bank, &other, "fee_open").await), (dec("0"), dec("0")));
        bank.expect(&[("1100", 0), ("3680", -10)]).await;
        post(&bank, &format!("/bank-transactions/{tx}/undo"), json!({})).await;
        assert_eq!((balance(&bank, &other, "open").await, balance(&bank, &other, "fee_open").await), (dec("200"), dec("10")));
        bank.expect(&[("1100", 210)]).await;
    });
}

async fn year(bank: &Bank) {
    let year = chrono::Local::now().format("%Y").to_string();
    let body = json!({ "name": year, "start_date": format!("{year}-01-01"), "end_date": format!("{year}-12-31") });
    bank.app.create(ADMIN, "/fiscal-years", body).await;
}

#[test]
fn a_fee_carries_the_vat_of_the_invoice() {
    run(|| async {
        let bank = Bank::open().await;
        year(&bank).await;
        let lines = json!([{ "description": "Work", "quantity": "1", "unit_price": "100",
            "account_id": bank.ledger("3400").await, "vat_rate_id": "vat-81" }]);
        let body = json!({ "contact_id": bank.customer, "issue_date": "2031-02-01", "due_date": "2031-03-03", "lines": lines });
        let invoice = bank.app.create(ADMIN, "/invoices", body).await;
        post(&bank, &format!("/invoices/{invoice}/send"), json!({})).await;
        remind(&bank, &invoice).await;
        // 10.00 as the customer pays it: 9.25 revenue and 0.75 VAT.
        assert_eq!((bank.balance("3680").await, bank.balance("2200").await), (dec("-9.25"), dec("-8.85")));
        post(&bank, &format!("/invoices/{invoice}/waive-fees"), json!({})).await;
        assert_eq!((bank.balance("3680").await, bank.balance("2200").await, bank.balance("1100").await),
            (dec("0"), dec("-8.1"), dec("108.1")));
    });
}

#[test]
fn an_uncertain_amount_is_shown_instead_of_reminded() {
    run(|| async {
        let bank = Bank::open().await;
        year(&bank).await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        bank.import(&[line("2031-02-12", "100.00", "Somebody", "", "")]).await;
        let levels = call(&bank, Method::GET, "/dunning/levels", None).await;
        let body = json!({ "dunning_level_id": levels[0]["id"], "send_email": false });
        let (status, why) = bank.app.call(ADMIN, Method::POST, &format!("/invoices/{invoice}/dunning"), Some(body)).await;
        assert!(status.is_client_error() && why.to_string().contains("bank statement"), "{why}");
        post(&bank, "/dunning/confirm", json!({})).await;
        let pending = call(&bank, Method::GET, "/dunning/pending", None).await;
        assert_eq!(pending["confirmed"], true, "{pending}");
    });
}

#[test]
fn old_credit_notes_are_shown_before_a_status_changes() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        credit_note(&bank, &invoice, "100").await;
        // As an earlier version left it.
        let old = format!("UPDATE invoices SET status = 'sent' WHERE id = '{invoice}'");
        bank.app.state.db.execute_unprepared(&old).await.unwrap();
        let found = call(&bank, Method::GET, "/credit-notes/affected-invoices", None).await;
        assert_eq!((found[0]["invoice_id"].as_str(), found[0]["open"].as_str().map(dec)), (Some(invoice.as_str()), Some(dec("0"))), "{found}");
        post(&bank, &format!("/credit-notes/affected-invoices/{invoice}/settle"), json!({})).await;
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "credited");
    });
}

#[test]
fn marking_as_paid_books_only_what_is_open() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        credit_note(&bank, &invoice, "30").await;
        let body = json!({ "payment_date": "2031-02-11", "bank_account_id": bank.account });
        post(&bank, &format!("/invoices/{invoice}/pay"), body).await;
        bank.expect(&[("1020", 70), ("1100", 0)]).await;
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "credited");
    });
}

#[test]
fn an_old_fee_counts_nowhere_until_somebody_decided() {
    run(|| async {
        let bank = Bank::open().await;
        year(&bank).await;
        let mut ids = Vec::new();
        for amount in ["100", "200", "300"] {
            let (invoice, _) = bank.invoice(&bank.customer, amount).await;
            remind(&bank, &invoice).await;
            ids.push(invoice);
        }
        // As a fee sent before the update stands after it.
        let db = &bank.app.state.db;
        db.execute_unprepared("UPDATE dunning_entries SET fee_check = 'check'").await.unwrap();
        assert_eq!(balance(&bank, &ids[0], "fee_open").await, dec("0"));
        assert_eq!(balance(&bank, &ids[0], "fee_unchecked").await, dec("10"));
        let (status, _) = bank.app.call(ADMIN, Method::POST, &format!("/invoices/{}/waive-fees", ids[0]), None).await;
        assert!(status.is_client_error());

        let owed = bank.balance("1100").await;
        let list = call(&bank, Method::GET, "/dunning/old-fees", None).await;
        let list = list.as_array().unwrap();
        assert_eq!(list.len(), 3, "{list:?}");
        for (invoice, decision) in ids.iter().zip(["paid", "open", "waive"]) {
            let entry = list.iter().find(|f| f["invoice_id"] == invoice.as_str()).unwrap();
            let path = format!("/dunning/old-fees/{}", entry["entry_id"].as_str().unwrap());
            post(&bank, &path, json!({ "decision": decision })).await;
        }
        assert_eq!(balance(&bank, &ids[0], "fee_open").await, dec("0"));
        assert_eq!(balance(&bank, &ids[1], "fee_open").await, dec("10"));
        assert_eq!(balance(&bank, &ids[2], "fee_waived").await, dec("10"));
        // Only waiving books.
        assert_eq!(bank.balance("1100").await, owed - dec("10"));
        assert_eq!(call(&bank, Method::GET, "/dunning/old-fees", None).await, json!([]));
    });
}

/// The screen sends no currency for a credit note; older ones have none stored.
#[test]
fn a_credit_note_without_currency_counts_against_the_invoice() {
    run(|| async {
        let bank = Bank::open().await;
        let lines = json!([{ "description": "Work", "quantity": "1", "unit_price": "100", "account_id": bank.ledger("3400").await }]);
        let body = json!({ "contact_id": bank.customer, "issue_date": "2031-02-01", "due_date": "2031-03-03",
            "currency_id": "cur-chf", "lines": lines });
        let invoice = bank.app.create(ADMIN, "/invoices", body).await;
        post(&bank, &format!("/invoices/{invoice}/send"), json!({})).await;
        credit_note(&bank, &invoice, "30").await;
        assert_eq!(balance(&bank, &invoice, "open").await, dec("70"));
        let db = &bank.app.state.db;
        db.execute_unprepared("UPDATE credit_notes SET currency_id = NULL").await.unwrap();
        assert_eq!(balance(&bank, &invoice, "open").await, dec("70"));
    });
}
