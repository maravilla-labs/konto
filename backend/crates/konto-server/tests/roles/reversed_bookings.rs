//! Journals of earlier versions took back the booking of a document and left
//! the document as it was. No money moves for such a record.

use axum::http::Method;
use konto_core::services::journal_service::JournalService;
use serde_json::{json, Value};

use crate::bank::Bank;
use crate::correction::{books, expense, refused};
use crate::harness::*;

/// What an earlier version let the journal do.
async fn reversed(bank: &Bank, path: &str) {
    let found = bank.app.call(ADMIN, Method::GET, path, None).await.1;
    let entry = found["journal_entry_id"].as_str().unwrap_or_else(|| panic!("{found}")).to_string();
    JournalService::reverse_entry(&bank.app.state.db, &entry, "u").await.unwrap();
}

async fn no(bank: &Bank, path: &str, body: Value) {
    let why = refused(bank, path, body).await;
    assert!(why.contains("booking_reversed"), "{path}: {why}");
}

#[test]
fn a_reversed_bill_is_in_no_payment_file_and_not_paid() {
    run(|| async {
        let (bank, _) = books().await;
        let made = expense(&bank, "108.10", "2031-02-01").await;
        let money = bank.ledger("1020").await;
        reversed(&bank, &format!("/expenses/{made}")).await;
        let today = chrono::Local::now().date_naive().to_string();
        let file = json!({ "expense_ids": [made], "bank_account_id": bank.account, "execution_date": today });
        no(&bank, "/expense-payments/export", file).await;
        no(&bank, &format!("/expenses/{made}/pay"), json!({ "payment_account_id": money, "payment_date": today })).await;
    });
}

#[test]
fn a_reversed_invoice_or_credit_note_takes_no_payment_and_is_not_used() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        let lines = json!([{ "description": "Back", "quantity": "1", "unit_price": "10",
            "account_id": bank.ledger("3400").await }]);
        let body = json!({ "contact_id": bank.customer, "invoice_id": invoice, "issue_date": "2031-02-10",
            "lines": lines });
        let note = bank.app.create(ADMIN, "/credit-notes", body).await;
        let issued = bank.app.call(ADMIN, Method::POST, &format!("/credit-notes/{note}/issue"), None).await;
        assert!(issued.0.is_success(), "{}", issued.1);
        reversed(&bank, &format!("/credit-notes/{note}")).await;
        no(&bank, &format!("/credit-notes/{note}/apply"), json!({})).await;

        let (other, _) = bank.invoice(&bank.customer, "50").await;
        reversed(&bank, &format!("/invoices/{other}")).await;
        let money = json!({ "amount": "50", "payment_date": "2031-02-11", "bank_account_id": bank.account });
        no(&bank, &format!("/invoices/{other}/payments"), money).await;
        let marked = json!({ "payment_date": "2031-02-11", "bank_account_id": bank.account });
        no(&bank, &format!("/invoices/{other}/pay"), marked).await;
    });
}
