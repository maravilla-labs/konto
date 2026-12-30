//! Matches from before they were remembered, closed years, and payments a bank
//! booked in one line.

use axum::http::Method;
use sea_orm::ConnectionTrait;
use serde_json::json;

use crate::bank::Bank;
use crate::camt::{line, statement, IBAN};
use crate::harness::*;

async fn sql(bank: &Bank, text: String) {
    bank.app.state.db.execute_unprepared(&text).await.unwrap();
}

/// Paid and matched the way it was done before.
async fn matched_before(bank: &Bank, invoice: &str, amount: &str, day: &str) {
    let pay = json!({ "payment_date": day, "bank_account_id": bank.account });
    let (status, answer) = bank.app.call(ADMIN, Method::POST, &format!("/invoices/{invoice}/pay"), Some(pay)).await;
    assert!(status.is_success(), "{answer}");
    let tx = bank.transaction(amount).await;
    sql(bank, format!("UPDATE bank_transactions SET status = 'matched', matched_invoice_id = '{invoice}' WHERE id = '{tx}'")).await;
}

#[test]
fn earlier_matches_are_undone_if_they_are_clear() {
    run(|| async {
        let bank = Bank::open().await;
        let (first, _) = bank.invoice(&bank.customer, "100").await;
        let (second, _) = bank.invoice(&bank.customer, "60").await;
        bank.import(&[line("2031-02-10", "100.00", "", "", "a"), line("2031-02-11", "60.00", "", "", "b")]).await;
        matched_before(&bank, &first, "100", "2031-02-10").await;
        // Paid on another day than the transaction: it may belong to something else.
        matched_before(&bank, &second, "60", "2031-02-20").await;
        bank.expect(&[("1020", 160), ("1100", 0)]).await;

        bank.undo("100").await;
        bank.expect(&[("1020", 60), ("1100", 100)]).await;
        assert_ne!(bank.status(&format!("/invoices/{first}")).await, "paid");
        let unclear = json!({ "transaction_id": bank.transaction("60").await, "bank_amount": "60" });
        assert!(bank.me.refused("undo_bank_match", unclear).await.contains("earlier version"));
        bank.expect(&[("1020", 60), ("1100", 100)]).await;
    });
}

#[test]
fn a_closed_year_and_an_entry_reversed_by_hand() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, _) = bank.invoice(&bank.customer, "100").await;
        bank.import(&[line("2031-02-10", "100.00", "", "", "")]).await;
        assert_eq!(bank.reconcile("100", json!({ "target_type": "invoice", "target_id": invoice })).await, None);
        sql(&bank, "UPDATE fiscal_years SET status = 'closed'".into()).await;
        let undo = json!({ "transaction_id": bank.transaction("100").await, "bank_amount": "100" });
        let why = bank.me.refused("undo_bank_match", undo).await;
        assert!(why.contains("closed") && why.contains("current year"), "{why}");
        bank.expect(&[("1020", 100), ("1100", 0)]).await;
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "paid");

        // As it could happen in earlier versions.
        sql(&bank, "UPDATE journal_entries SET status = 'reversed' WHERE reference LIKE 'PAY-%'".into()).await;
        let undone = bank.undo("100").await;
        assert_eq!(undone["reversed_journal_entry_ids"], json!([]));
        bank.expect(&[("1020", 0), ("1100", 100)]).await;
        assert_ne!(bank.status(&format!("/invoices/{invoice}")).await, "paid");
    });
}

/// Three customers paid with a reference, and the bank booked one sum.
fn collective() -> String {
    let part = |amount: &str, name: &str| format!(
        "<TxDtls><Refs><EndToEndId>E-{name}</EndToEndId></Refs><Amt Ccy=\"CHF\">{amount}</Amt><CdtDbtInd>CRDT</CdtDbtInd>\
         <RltdPties><Dbtr><Nm>{name}</Nm></Dbtr></RltdPties><RmtInf><Ustrd>For {name}</Ustrd></RmtInf></TxDtls>");
    let one = statement(IBAN, &[line("2031-02-10", "60.00", "", "", "")]);
    let (from, to) = (one.find("<TxDtls>").unwrap(), one.find("</NtryDtls>").unwrap());
    let parts = [part("10.00", "Anna"), part("20.00", "Bruno"), part("30.00", "Carla")].concat();
    format!("{}{parts}{}", &one[..from], &one[to..])
}

#[test]
fn payments_booked_together_are_shown_one_by_one() {
    run(|| async {
        let bank = Bank::open().await;
        let import = || bank.me.ok("import_bank_statement", json!({ "xml": collective() }));
        assert_eq!(import().await["imported_count"], 3);
        assert_eq!(import().await["imported_count"], 0);
        let rows = bank.me.ok("find_bank_transactions", json!({})).await["data"].clone();
        let bruno = rows.as_array().unwrap().iter().find(|r| r["counterparty_name"] == "Bruno").unwrap().clone();
        assert_eq!((&bruno["description"], &bruno["end_to_end_id"], &bruno["currency"]), (&json!("For Bruno"), &json!("E-Bruno"), &json!("CHF")));

        // Imported as one sum before: it stays that way.
        sql(&bank, "DELETE FROM bank_transactions WHERE amount <> 10".into()).await;
        sql(&bank, "UPDATE bank_transactions SET amount = 60, counterparty_name = 'Carla', description = 'For Anna', end_to_end_id = NULL".into()).await;
        let again = import().await;
        assert_eq!((&again["imported_count"], &again["already_known"]), (&json!(0), &json!(1)), "{again}");
    });
}
