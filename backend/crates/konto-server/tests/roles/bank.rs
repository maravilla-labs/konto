//! Reconciling a bank account through the assistants' tools, and taking a wrong
//! match back. The ledger is checked after every step.

use axum::http::Method;
use konto_db::entities::{account, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use serde_json::{json, Value};

use crate::camt::{line, statement, Line, IBAN};
use crate::harness::*;
use crate::mcp::{assistants, Assistant};

pub fn id(value: &Value) -> String {
    value["id"].as_str().unwrap_or_else(|| panic!("{value}")).to_string()
}

pub struct Bank {
    pub app: App,
    pub me: Assistant,
    pub account: String,
    pub customer: String,
}

impl Bank {
    pub async fn open() -> Self {
        let app = app().await;
        app.create_year().await;
        let me = assistants(&app).await(ADMIN);
        let customer = app.create(ADMIN, "/contacts", json!({ "contact_type": "company", "name1": "Example GmbH" })).await;
        let mut bank = Self { app, me, account: String::new(), customer };
        let body = json!({ "name": "Main", "bank_name": "Musterbank", "iban": "CH93 0076 2011 6238 5295 7",
                           "currency_id": "cur-chf", "account_id": bank.ledger("1020").await, "is_default": true });
        bank.account = bank.app.create(ADMIN, "/bank-accounts", body).await;
        bank
    }

    pub async fn ledger(&self, number: &str) -> String {
        let number: i32 = number.parse().unwrap();
        let found = account::Entity::find().filter(account::Column::Number.eq(number)).one(&self.app.state.db).await;
        found.unwrap().unwrap().id
    }

    /// Debit minus credit of what is posted.
    pub async fn balance(&self, number: &str) -> Decimal {
        let account = self.ledger(number).await;
        let db = &self.app.state.db;
        let posted = journal_entry::Entity::find().filter(journal_entry::Column::Status.eq("posted")).all(db).await.unwrap();
        let lines = journal_line::Entity::find().filter(journal_line::Column::AccountId.eq(account)).all(db).await.unwrap();
        let counts = lines.iter().filter(|l| posted.iter().any(|e| e.id == l.journal_entry_id));
        counts.map(|l| l.debit_amount - l.credit_amount).sum::<Decimal>().round_dp(2)
    }

    pub async fn expect(&self, balances: &[(&str, i64)]) {
        for (number, wanted) in balances {
            assert_eq!(self.balance(number).await, Decimal::from(*wanted), "{number}");
        }
    }

    /// An issued invoice and its number.
    pub async fn invoice(&self, customer: &str, amount: &str) -> (String, String) {
        let lines = json!([{ "description": "Work", "quantity": "1", "unit_price": amount, "account_id": self.ledger("3400").await }]);
        let body = json!({ "contact_id": customer, "issue_date": "2031-02-01", "due_date": "2031-03-03", "lines": lines });
        let invoice = self.app.create(ACCOUNTANT, "/invoices", body).await;
        let (status, sent) = self.app.call(ACCOUNTANT, Method::POST, &format!("/invoices/{invoice}/send"), None).await;
        assert!(status.is_success(), "{sent}");
        (invoice, sent["invoice_number"].as_str().unwrap().into())
    }

    pub async fn status(&self, path: &str) -> String {
        self.app.call(ADMIN, Method::GET, path, None).await.1["status"].as_str().unwrap().to_string()
    }

    pub async fn import(&self, lines: &[Line<'_>]) -> Value {
        self.me.ok("import_bank_statement", json!({ "xml": statement(IBAN, lines) })).await
    }

    pub async fn transaction(&self, amount: &str) -> String {
        let all = self.me.ok("find_bank_transactions", json!({ "per_page": 100 })).await;
        let wanted: Decimal = amount.parse().unwrap();
        let rows = all["data"].as_array().unwrap();
        let found = rows.iter().find(|r| r["amount"].as_str().unwrap().parse::<Decimal>().unwrap() == wanted);
        id(found.unwrap_or_else(|| panic!("{amount}: {all}")))
    }

    /// Why a match was refused, or nothing if it worked.
    pub async fn reconcile(&self, amount: &str, mut item: Value) -> Option<String> {
        item["transaction_id"] = json!(self.transaction(amount).await);
        let answer = self.me.ok("reconcile_bank", json!({ "items": [item] })).await;
        assert_eq!(answer["done_count"].as_u64().unwrap() + answer["failed_count"].as_u64().unwrap(), 1);
        answer["results"][0]["reason"].as_str().map(String::from)
    }

    pub async fn undo(&self, amount: &str) -> Value {
        self.me.ok("undo_bank_match", json!({ "transaction_id": self.transaction(amount).await, "bank_amount": amount })).await
    }

    pub async fn suggested(&self, amount: &str) -> Vec<Value> {
        let all = self.me.ok("bank_suggestions", json!({ "bank_account_id": self.account })).await;
        let wanted: Decimal = amount.parse().unwrap();
        let rows = all["data"].as_array().unwrap().iter();
        let row = rows.clone().find(|r| r["transaction"]["amount"].as_str().unwrap().parse::<Decimal>().unwrap() == wanted);
        row.unwrap()["suggestions"].as_array().unwrap().clone()
    }
}

fn to(kind: &str, id: &str) -> Value {
    json!({ "target_type": kind, "target_id": id })
}

#[test]
fn takes_over_what_somebody_else_began() {
    run(|| async {
        let bank = Bank::open().await;
        let (first, number) = bank.invoice(&bank.customer, "1000").await;
        let other = bank.app.create(ADMIN, "/contacts", json!({ "contact_type": "company", "name1": "Muster AG" })).await;
        let (twin_a, _) = bank.invoice(&other, "250").await;
        let (twin_b, _) = bank.invoice(&other, "250").await;
        let (by_name, _) = bank.invoice(&bank.customer, "77").await;

        // The accountant uploads the file and sets one line aside; then the assistant goes on.
        let text = format!("Rechnung {number} danke");
        let lines = [
            line("2031-02-10", "1000.00", "Somebody", "", &text), line("2031-02-11", "250.00", "Muster AG", "", "Zahlung"),
            line("2031-02-12", "77.00", "EXAMPLE GmbH", "", "Zahlung"), line("2031-02-13", "-12.50", "Musterbank", "", "Fees"),
            line("2031-02-14", "5.00", "Musterbank", "", "Interest"),
        ];
        let path = format!("/bank-transactions/import/{}", bank.account);
        let (status, answer) = bank.app.upload_text(ACCOUNTANT, &path, "march.xml", &statement(IBAN, &lines)).await;
        assert!(status.is_success(), "{answer}");
        let fee = bank.transaction("-12.5").await;
        bank.app.call(ACCOUNTANT, Method::POST, &format!("/bank-transactions/{fee}/ignore"), None).await;

        let status = bank.me.ok("bank_status", json!({})).await;
        let status = &status["rows"][0];
        assert_eq!((&status["unmatched_count"], &status["ignored_count"]), (&json!(4), &json!(1)), "{status}");
        assert_eq!(status["bank_balance"].as_str().unwrap().parse::<Decimal>().unwrap(), Decimal::new(131_950, 2));

        // Two invoices over the same amount: nobody can tell.
        let twins = bank.suggested("250").await;
        assert!(twins.len() == 2 && twins.iter().all(|s| s["certain"] == false), "{twins:?}");
        let matched = json!({ "action": "match_bank_automatically", "arguments": { "bank_account_id": bank.account, "name": "Main" } });
        let done = bank.me.ok("final_action", matched).await;
        assert_eq!((&done["matched_count"], &done["unmatched_count"]), (&json!(2), &json!(2)), "{done}");
        for (invoice, wanted) in [(&first, "paid"), (&by_name, "paid"), (&twin_a, "overdue"), (&twin_b, "overdue")] {
            let status = bank.status(&format!("/invoices/{invoice}")).await;
            assert!(status == wanted || (wanted == "overdue" && status == "sent"), "{status}");
        }
        bank.expect(&[("1020", 1077), ("1100", 500)]).await;
        assert_eq!(bank.reconcile("250", to("invoice", &twin_b)).await, None);
        assert_eq!(bank.reconcile("5", to("account", &bank.ledger("3400").await)).await, None);
        bank.expect(&[("1020", 1332), ("1100", 250)]).await;

        // The same file again, now through the assistant.
        let again = bank.import(&lines).await;
        assert_eq!((&again["imported_count"], &again["already_known"]), (&json!(0), &json!(5)), "{again}");
        bank.undo("-12.5").await;
        let fees = bank.ledger("6000").await;
        assert_eq!(bank.reconcile("-12.5", to("account", &fees)).await, None);
        let status = bank.me.ok("bank_status", json!({})).await["rows"][0].clone();
        assert_eq!(status["unmatched_count"], 0);
        assert!(status["difference"].as_str().unwrap().parse::<Decimal>().unwrap().is_zero(), "{status}");

        // Next time the account is known.
        bank.import(&[line("2031-03-13", "-13.50", "Musterbank", "", "Fees")]).await;
        let known = bank.suggested("-13.5").await;
        assert_eq!((&known[0]["target_id"], &known[0]["reasons"][0]), (&json!(fees), &json!("used_before")));
    });
}

#[test]
fn part_payments_and_differences() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, number) = bank.invoice(&bank.customer, "1000").await;
        let reference = konto_core::services::qr_bill::generate_creditor_reference(&number);
        bank.import(&[
            line("2031-02-10", "400.00", "", &reference, ""), line("2031-02-11", "590.00", "", "", "Rest"),
            line("2031-02-12", "700.00", "", "", "Too much"), line("2031-02-13", "300.00", "", "", "Two at once"),
        ]).await;
        assert!(bank.suggested("400").await[0]["certain"] == true);
        assert_eq!(bank.reconcile("400", to("invoice", &invoice)).await, None);
        let path = format!("/invoices/{invoice}");
        assert_eq!(bank.status(&path).await, "partial");
        bank.expect(&[("1020", 400), ("1100", 600)]).await;

        let why = bank.reconcile("700", to("invoice", &invoice)).await.unwrap();
        assert!(why.contains("difference of 100.00"), "{why}");
        bank.expect(&[("1020", 400), ("1100", 600)]).await;

        // The customer's bank kept 10 for itself.
        let fees = bank.ledger("6000").await;
        let less = json!({ "target_type": "invoice", "target_id": invoice, "difference_account_id": fees });
        assert_eq!(bank.reconcile("590", less).await, None);
        assert_eq!(bank.status(&path).await, "paid");
        bank.expect(&[("1020", 990), ("1100", 0), ("6000", 10)]).await;

        // Only this payment is taken back.
        bank.undo("590").await;
        assert_eq!(bank.status(&path).await, "partial");
        bank.expect(&[("1020", 400), ("1100", 600), ("6000", 0)]).await;
        bank.undo("400").await;
        assert!(["sent", "overdue"].contains(&bank.status(&path).await.as_str()));
        bank.expect(&[("1020", 0), ("1100", 1000)]).await;

        let (second, _) = bank.invoice(&bank.customer, "200").await;
        let parts = json!({ "parts": [
            { "target_type": "invoice", "target_id": second }, { "target_type": "invoice", "target_id": invoice, "amount": "90" },
            { "target_type": "account", "target_id": bank.ledger("3400").await }] });
        assert_eq!(bank.reconcile("300", parts).await, None);
        assert_eq!((bank.status(&path).await, bank.status(&format!("/invoices/{second}")).await), ("partial".into(), "paid".into()));
        bank.expect(&[("1020", 300), ("1100", 910), ("3400", -1210)]).await;
        bank.undo("300").await;
        bank.expect(&[("1020", 0), ("1100", 1200), ("3400", -1200)]).await;
    });
}

#[test]
fn an_expense_is_undone_only_at_the_bank() {
    run(|| async {
        let bank = Bank::open().await;
        let body = json!({ "description": "Paper", "amount": "42.00", "currency_id": "cur-chf", "expense_date": "2031-02-01" });
        let expense = bank.app.create(ACCOUNTANT, "/expenses", body).await;
        let path = format!("/expenses/{expense}");
        bank.app.call(ACCOUNTANT, Method::POST, &format!("{path}/approve"), Some(json!({}))).await;
        let open = bank.me.ok("read_action", json!({ "action": "bank_open_items" })).await["rows"].clone();
        assert_eq!((&open[0]["target_type"], &open[0]["target_id"], open.as_array().unwrap().len()), (&json!("expense"), &json!(expense), 1));
        bank.import(&[line("2031-02-10", "-42.00", "Paper Ltd", "", ""), line("2031-02-11", "-40.00", "Paper Ltd", "", "")]).await;
        assert!(bank.reconcile("-40", to("expense", &expense)).await.unwrap().contains("difference of 2.00"));
        assert_eq!(bank.reconcile("-42", to("expense", &expense)).await, None);
        assert_eq!(bank.status(&path).await, "paid");
        bank.expect(&[("1020", -42), ("2000", 0)]).await;

        let tx = bank.me.ok("find_bank_transactions", json!({ "status": "matched" })).await["data"][0].clone();
        let entry = tx["matches"][0]["journal_entry_id"].as_str().unwrap();
        let (status, why) = bank.app.call(ACCOUNTANT, Method::POST, &format!("/journal/{entry}/reverse"), None).await;
        assert_eq!((status.as_u16(), &why["error"]), (400, &json!("bank_entry_matched")), "{why}");
        let (status, _) = bank.app.call(ACCOUNTANT, Method::POST, &format!("{path}/cancel"), None).await;
        assert!(status.is_client_error());

        bank.undo("-42").await;
        assert_eq!(bank.status(&path).await, "approved");
        bank.expect(&[("1020", 0), ("2000", -42)]).await;
        let wrong = json!({ "transaction_id": bank.transaction("-42").await, "bank_amount": "-42" });
        assert!(bank.me.refused("undo_bank_match", wrong).await.contains("nothing to undo"));
        let (status, _) = bank.app.call(ACCOUNTANT, Method::POST, &format!("{path}/cancel"), None).await;
        assert!(status.is_success());
        bank.expect(&[("1020", 0), ("2000", 0)]).await;
    });
}

#[test]
fn what_is_in_the_journal_is_not_booked_again() {
    run(|| async {
        let bank = Bank::open().await;
        let (invoice, _) = bank.invoice(&bank.customer, "80").await;
        let pay = json!({ "amount": "80", "payment_date": "2031-02-09", "bank_account_id": bank.account });
        bank.app.call(ACCOUNTANT, Method::POST, &format!("/invoices/{invoice}/payments"), Some(pay)).await;
        bank.import(&[line("2031-02-10", "80.00", "Example GmbH", "", "")]).await;
        let found = bank.suggested("80").await[0].clone();
        assert_eq!((&found["target_type"], &found["reasons"][0]), (&json!("entry"), &json!("already_booked")), "{found}");
        assert_eq!(bank.reconcile("80", to("entry", found["target_id"].as_str().unwrap())).await, None);
        bank.expect(&[("1020", 80), ("1100", 0)]).await;
        bank.undo("80").await;
        bank.expect(&[("1020", 80), ("1100", 0)]).await;
        assert_eq!(bank.status(&format!("/invoices/{invoice}")).await, "paid");
    });
}
