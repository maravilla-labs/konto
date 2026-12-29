//! Whole tasks with credit notes, expenses, the bank and the journal, as an
//! assistant does them.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

use crate::harness::*;
use crate::mcp::{assistants, Assistant};

fn id(value: &Value) -> String {
    value["id"].as_str().unwrap_or_else(|| panic!("{value}")).to_string()
}

async fn account(me: &Assistant, number: &str) -> String {
    id(&me.ok("find_accounts", json!({ "search": number })).await[0])
}

fn act(action: &str, arguments: Value) -> Value {
    json!({ "action": action, "arguments": arguments })
}

/// An issued invoice over 1000 without VAT.
async fn invoice(me: &Assistant, contact: &str) -> String {
    let lines = json!([{ "description": "Work", "quantity": "10", "unit_price": "100", "account_id": account(me, "3400").await }]);
    let draft = json!({ "contact_id": contact, "issue_date": "2031-02-01", "due_date": "2031-03-03", "lines": lines });
    let invoice = id(&me.ok("create_invoice_draft", draft).await);
    me.ok("issue_invoice", json!({ "invoice_id": invoice, "recipient": "Example GmbH", "total": "1000" })).await;
    invoice
}

async fn customer(me: &Assistant) -> String {
    id(&me.ok("create_contact", json!({ "contact_type": "company", "name1": "Example GmbH" })).await)
}

#[test]
fn a_credit_note_and_an_invoice_that_repeats() {
    run(|| async {
        let app = app().await;
        app.create_year().await;
        let me = assistants(&app).await(ACCOUNTANT);
        let contact = customer(&me).await;
        let invoice_id = invoice(&me, &contact).await;
        let line = |price: &str, account: &str| json!([{ "description": "Discount", "quantity": 1, "unit_price": price, "account_id": account }]);
        let revenue = account(&me, "3400").await;
        let draft = json!({ "contact_id": contact, "invoice_id": invoice_id, "issue_date": "2031-02-10", "lines": line("200", &revenue) });
        let note = id(&me.ok("create_credit_note_draft", draft).await);
        me.ok("change_action", act("update_credit_note_draft", json!({ "credit_note_id": note, "notes": "As agreed" }))).await;
        let shown = me.ok("read_action", act("get_credit_note", json!({ "credit_note_id": note }))).await;
        assert_eq!((&shown["notes"], &shown["invoice_id"]), (&json!("As agreed"), &json!(invoice_id)));
        let issue = |total: &str| json!({ "credit_note_id": note, "recipient": "Example GmbH", "total": total });
        assert!(me.refused("issue_credit_note", issue("2000")).await.contains("total"));
        assert_eq!(me.ok("issue_credit_note", issue("200.00")).await["status"], "issued");
        me.ok("final_action", act("mark_credit_note_applied", json!({ "credit_note_id": note, "total": 200 }))).await;

        let second = invoice(&me, &contact).await;
        let cancel = json!({ "invoice_id": second, "recipient": "example gmbh", "total": "1'000.00" });
        me.ok("cancel_invoice", cancel).await;
        assert_eq!(me.ok("get_invoice", json!({ "invoice_id": second })).await["status"], "cancelled");

        let monthly = json!({ "contact_id": contact, "frequency": "monthly", "next_run_date": "2031-05-01", "notes": "Hosting",
                              "lines": line("50", &revenue) });
        let monthly = id(&me.ok("add_action", act("create_recurring_invoice", monthly)).await);
        me.ok("change_action", act("update_recurring_invoice", json!({ "recurring_invoice_id": monthly, "frequency": "quarterly" }))).await;
        let shown = me.ok("read_action", act("get_recurring_invoice", json!({ "recurring_invoice_id": monthly }))).await;
        assert_eq!(shown["frequency"], "quarterly");
        assert!(shown["template_data"].to_string().contains("Hosting") && shown["template_data"].to_string().contains("50"), "{shown}");
    });
}

#[test]
fn an_expense_from_receipt_to_payment() {
    run(|| async {
        let app = app().await;
        app.create_year().await;
        let me = assistants(&app).await(ACCOUNTANT);
        let options = me.ok("booking_options", json!({})).await;
        let category = options["expense_categories"][0].clone();
        let draft = json!({ "description": "Train ticket", "amount": "42.00", "expense_date": "2031-01-10", "currency_id": "cur-chf", "category_id": id(&category) });
        let expense = id(&me.ok("create_expense_draft", draft).await);
        me.ok("change_action", act("update_expense_draft", json!({ "expense_id": expense, "amount": 43.5 }))).await;
        let shown = me.ok("get_expense", json!({ "expense_id": expense })).await;
        assert_eq!((&shown["description"], &shown["category_id"]), (&json!("Train ticket"), &category["id"]));
        assert_eq!(shown["category_name"], category["name"]);
        assert!(me.refused("approve_expense", json!({ "expense_id": expense, "total": "42" })).await.contains("total"));
        me.ok("approve_expense", json!({ "expense_id": expense, "total": "43.5" })).await;
        let pay = json!({ "expense_id": expense, "total": "43.50", "payment_account_id": account(&me, "1020").await, "payment_date": "2031-01-20" });
        me.ok("record_expense_payment", pay).await;
        assert_eq!(me.ok("get_expense", json!({ "expense_id": expense })).await["status"], "paid");
    });
}

fn statement(amount: &str) -> String {
    let xml = format!(
        "<?xml version=\"1.0\"?><Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.08\"><BkToCstmrStmt><Stmt><Ntry>\
         <Amt Ccy=\"CHF\">{amount}</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2031-02-20</Dt></BookgDt><ValDt><Dt>2031-02-20</Dt></ValDt>\
         <AcctSvcrRef>REF{amount}</AcctSvcrRef><AddtlNtryInf>Payment</AddtlNtryInf></Ntry></Stmt></BkToCstmrStmt></Document>"
    );
    STANDARD.encode(xml)
}

#[test]
fn a_bank_line_pays_only_what_fits() {
    run(|| async {
        let app = app().await;
        app.create_year().await;
        let me = assistants(&app).await(ADMIN);
        let contact = customer(&me).await;
        let invoice = invoice(&me, &contact).await;
        let bank = json!({ "name": "Main", "bank_name": "Musterbank", "iban": "CH9300762011623852957", "currency_id": "cur-chf",
                           "account_id": account(&me, "1020").await, "is_default": true });
        let bank = id(&me.ok("add_action", act("create_bank_account", bank)).await);
        for amount in ["400.00", "1000.00", "7.00"] {
            let file = json!({ "bank_account_id": bank, "content_base64": statement(amount), "file_name": "statement.xml" });
            me.ok("import_bank_statement", file).await;
        }
        let lines = me.ok("find_bank_transactions", json!({ "status": "unmatched" })).await;
        let line = |amount: &str| {
            let rows = lines["data"].as_array().unwrap();
            id(rows.iter().find(|r| r["amount"].as_str().unwrap().starts_with(amount)).unwrap())
        };
        let pays = |line: String| json!({ "transaction_id": line, "target_type": "invoice", "target_id": invoice });
        assert!(me.refused("match_bank_transaction", pays(line("400"))).await.contains("differ"));
        me.ok("match_bank_transaction", pays(line("1000"))).await;
        assert_eq!(me.ok("get_invoice", json!({ "invoice_id": invoice })).await["status"], "paid");
        let interest = json!({ "transaction_id": line("7"), "debit_account_id": account(&me, "1020").await,
                               "credit_account_id": account(&me, "3400").await });
        me.ok("book_bank_transaction", interest).await;
    });
}

#[test]
fn the_journal_and_the_year() {
    run(|| async {
        let app = app().await;
        app.create_year().await;
        let me = assistants(&app).await(ACCOUNTANT);
        let (bank, rent) = (account(&me, "1020").await, account(&me, "6000").await);
        let entry = json!({ "date": "2031-01-31", "description": "Rent", "lines": [
            { "account_id": rent, "debit_amount": "900", "credit_amount": "0" },
            { "account_id": bank, "debit_amount": "0", "credit_amount": "900" }] });
        let made = me.ok("create_journal_draft", entry).await;
        let entry = made["id"].as_str().or(made["entry"]["id"].as_str()).unwrap().to_string();
        me.ok("post_journal_entry", json!({ "entry_id": entry, "total": "900" })).await;
        assert!(me.refused("reverse_journal_entry", json!({ "entry_id": entry, "description": "Other" })).await.contains("description"));
        me.ok("reverse_journal_entry", json!({ "entry_id": entry, "description": "Rent" })).await;
        let shown = me.ok("get_journal_entry", json!({ "entry_id": entry })).await;
        assert_eq!(shown["entry"]["status"], "reversed", "{shown}");
        assert!(shown["lines"][0]["account_name"].as_str().is_some(), "{shown}");

        let years = me.ok("read_action", act("find_fiscal_years", json!({}))).await;
        let year = years["data"].as_array().or(years["rows"].as_array()).unwrap().iter().find(|y| y["name"] == "2031").unwrap();
        let close = |name: &str| act("close_fiscal_year", json!({ "fiscal_year_id": id(year), "name": name }));
        assert!(me.refused("final_action", close("2030")).await.contains("name"));

        // All accounts would be too long for one answer.
        let rates = me.ok("read_action", act("list_default_accounts", json!({}))).await;
        assert!(rates["pages"] == 1 && !rates["rows"].as_array().unwrap().is_empty(), "{rates}");
    });
}
