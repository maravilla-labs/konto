//! From a receipt to the ledger and back, and files on journal entries.

use axum::http::Method;
use base64::{Engine, engine::general_purpose::STANDARD};
use sea_orm::{ConnectionTrait, EntityTrait};
use serde_json::{json, Value};

use crate::bank::{id, Bank};
use crate::camt::line;
use crate::harness::*;
use crate::mcp::{assistants, Assistant};

const NAME: &str = "Quittung \"Müller\" März.pdf";

fn receipt(text: &str) -> String {
    STANDARD.encode(format!("%PDF-1.4 {text}"))
}

async fn rate(me: &Assistant) -> String {
    let options = me.ok("booking_options", json!({})).await;
    let all = options["vat_rates"].as_array().unwrap().iter();
    let found = all.clone().find(|r| r["vat_type"] == "input" && r["rate"].to_string().trim_matches('"').starts_with("8.1") && r["vat_category"] != "acquisition");
    id(found.unwrap_or_else(|| panic!("{options}")))
}

#[test]
fn a_receipt_becomes_a_paid_expense() {
    run(|| async {
        let bank = Bank::open().await;
        let me = &bank.me;
        let mut draft = json!({ "description": "Paper", "amount": "42.00", "currency_id": "cur-chf", "expense_date": "2031-02-01",
            "vat_rate_id": rate(me).await, "content_base64": receipt("one"), "file_name": NAME });
        let made = me.ok("create_expense_draft", draft.clone()).await;
        let expense = id(&made);
        // What the receipt says is what is recorded, to the cent.
        assert_eq!((&made["total"], &made["vat_amount"], &made["amount"]), (&json!("42"), &json!("3.15"), &json!("38.85")), "{made}");
        assert_eq!(made["file"]["file_name"], NAME, "{made}");

        let again = me.refused("create_expense_draft", draft.clone()).await;
        assert!(again.contains(&expense), "{again}");
        draft["another_one"] = json!(true);
        let other = id(&me.ok("create_expense_draft", draft).await);
        me.ok("cancel_expense", json!({ "expense_id": other, "total": "42" })).await;

        // Without an amount the total stays, whatever else changes.
        let changed = me.ok("update_expense_draft", json!({ "expense_id": expense, "description": "Paper and pens" })).await;
        assert_eq!((&changed["total"], &changed["vat_amount"]), (&json!("42"), &json!("3.15")), "{changed}");

        me.ok("approve_expense", json!({ "expense_id": expense, "total": "42.00" })).await;
        let balances = [bank.balance("2000").await, bank.balance("1170").await].map(|b| b.to_string());
        assert_eq!(balances, ["-42", "3.15"]);
        let shown = me.ok("get_expense", json!({ "expense_id": expense })).await;
        let file = shown["receipts"][0].clone();
        assert_eq!(file["file_name"], NAME);
        let read = me.tool("read_file", json!({ "target": "expense", "file_id": file["id"] })).await;
        assert!(read["content"].to_string().contains("März"), "{read}");

        // From the booking back to the receipt.
        let entry = shown["journal_entry_id"].as_str().unwrap();
        let files = me.ok("list_files", json!({ "target": "journal_entry", "target_id": entry })).await;
        assert_eq!((&files["belongs_to"][0]["id"], &files["belongs_to"][0]["files"][0]["id"]), (&json!(expense), &file["id"]), "{files}");

        bank.import(&[line("2031-02-10", "-42.00", "Paper Ltd", "", "")]).await;
        assert_eq!(bank.reconcile("-42", json!({ "target_type": "expense", "target_id": expense })).await, None);
        bank.expect(&[("2000", 0), ("1020", -42)]).await;
        me.refused("cancel_expense", json!({ "expense_id": expense, "total": "42" })).await;
        bank.undo("-42").await;
        me.ok("cancel_expense", json!({ "expense_id": expense, "total": "42" })).await;
        bank.expect(&[("2000", 0), ("1170", 0), ("1020", 0)]).await;
        me.ok("read_file", json!({ "target": "expense", "file_id": file["id"] })).await;
    });
}

#[test]
fn both_ways_to_add_a_receipt_lead_to_one_list() {
    run(|| async {
        let bank = Bank::open().await;
        let (app, me) = (&bank.app, &bank.me);
        let expense = app.create(EMPLOYEE, "/expenses", expense()).await;
        let path = format!("/expenses/{expense}");
        // As the screen of earlier versions does it, and as an assistant does.
        let (status, answer) = app.upload(EMPLOYEE, &format!("{path}/receipt"), "screen.pdf").await;
        assert!(status.is_success(), "{answer}");
        me.ok("attach_file", json!({ "target": "expense", "target_id": expense, "content_base64": receipt("two"), "file_name": "assistant.pdf" })).await;
        // Kept apart by an earlier version.
        app.state.storage.upload("receipts/old.pdf", b"%PDF-1.4 old", "").await.unwrap();
        app.state.db.execute_unprepared("UPDATE expenses SET receipt_url = '/uploads/receipts/old.pdf'").await.unwrap();

        let (_, list) = app.call(EMPLOYEE, Method::GET, &format!("{path}/receipts"), None).await;
        let names: Vec<&str> = list.as_array().unwrap().iter().map(|f| f["file_name"].as_str().unwrap()).collect();
        assert_eq!(names, ["receipt.pdf", "screen.pdf", "assistant.pdf"]);
        let files = me.ok("list_files", json!({ "target": "expense", "target_id": expense })).await["files"].clone();
        for file in files.as_array().unwrap() {
            let shown = me.tool("read_file", json!({ "target": "expense", "file_id": file["id"] })).await;
            assert!(shown["isError"] != true, "{shown}");
        }

        // Somebody else's receipts stay closed, whichever way they were added.
        let theirs = app.create(ADMIN, "/expenses", expense_of_day("2031-01-03")).await;
        app.upload(ADMIN, &format!("/expenses/{theirs}/receipts"), "a.pdf").await;
        app.state.db.execute_unprepared(&format!("UPDATE expenses SET receipt_url = '/uploads/receipts/old.pdf' WHERE id = '{theirs}'")).await.unwrap();
        let employee = assistants(app).await(EMPLOYEE);
        employee.refused("list_files", json!({ "target": "expense", "target_id": theirs })).await;
        employee.refused("read_file", json!({ "target": "expense", "file_id": format!("first-{theirs}") })).await;

        let old = json!({ "expense_id": expense, "file_id": files[0]["id"], "file_name": "screen.pdf" });
        assert!(me.refused("delete_expense_receipt", old).await.contains("file_name"));
        let old = json!({ "expense_id": expense, "file_id": files[0]["id"], "file_name": "receipt.pdf" });
        me.ok("delete_expense_receipt", old).await;
        me.ok("delete_expense_receipt", json!({ "expense_id": expense, "file_id": files[1]["id"], "file_name": "screen.pdf" })).await;
        let left = me.ok("list_files", json!({ "target": "expense", "target_id": expense })).await["files"].clone();
        assert_eq!((left.as_array().unwrap().len(), &left[0]["file_name"]), (1, &json!("assistant.pdf")));
        // With the expense its files go.
        me.ok("final_action", json!({ "action": "delete_expense_draft", "arguments": { "expense_id": expense, "total": "42" } })).await;
        assert_eq!(konto_db::entities::expense_receipt::Entity::find().all(&app.state.db).await.unwrap().len(), 1);
    });
}

fn expense_of_day(day: &str) -> Value {
    let mut body = expense();
    body["expense_date"] = json!(day);
    body
}

#[test]
fn journal_entries_have_vouchers() {
    run(|| async {
        let bank = Bank::open().await;
        let me = &bank.me;
        let line = |account: String, debit: &str, credit: &str| json!({ "account_id": account, "debit_amount": debit, "credit_amount": credit });
        let mut draft = json!({ "date": "2031-02-01", "description": "Cash", "content_base64": receipt("voucher"), "file_name": NAME,
            "lines": [line(bank.ledger("1000").await, "10", "0"), line(bank.ledger("1020").await, "0", "10")] });
        let made = me.ok("create_journal_draft", draft.clone()).await;
        let entry = id(&made["entry"]);
        let first = made["file"]["file_id"].clone();
        assert!(first.is_string(), "{made}");
        me.ok("post_journal_entry", json!({ "entry_id": entry, "total": "10" })).await;
        // Also when it is posted already.
        me.ok("attach_file", json!({ "target": "journal_entry", "target_id": entry, "content_base64": receipt("more"), "file_name": "more.pdf" })).await;
        let shown = me.ok("get_journal_entry", json!({ "entry_id": entry })).await;
        assert_eq!(shown["files"].as_array().unwrap().len(), 2, "{shown}");
        me.ok("read_file", json!({ "target": "journal_entry", "file_id": first })).await;
        me.ok("delete_journal_file", json!({ "entry_id": entry, "file_id": first, "file_name": NAME })).await;

        // Not what its name says.
        draft["content_base64"] = json!(STANDARD.encode("MZ"));
        me.refused("create_journal_draft", draft).await;
        assert_eq!(me.ok("find_journal_entries", json!({ "search": "Cash" })).await["total"], 1);

        let body = json!({ "name": "Reader", "read_only": true });
        let (_, key) = bank.app.call(ADMIN, Method::POST, "/api-keys", Some(body)).await;
        let reader = Assistant { address: me.address.clone(), token: key["key"].as_str().unwrap().into() };
        let left = reader.ok("list_files", json!({ "target": "journal_entry", "target_id": entry })).await["files"][0].clone();
        reader.ok("read_file", json!({ "target": "journal_entry", "file_id": left["id"] })).await;
        let add = json!({ "target": "journal_entry", "target_id": entry, "content_base64": receipt("x"), "file_name": "x.pdf" });
        let remove = json!({ "entry_id": entry, "file_id": left["id"], "file_name": left["file_name"] });
        let employee = assistants(&bank.app).await(EMPLOYEE);
        for (tool, given) in [("attach_file", add), ("delete_journal_file", remove)] {
            assert!(reader.refused(tool, given.clone()).await.contains("only given permission to read"), "{tool}");
            assert!(employee.refused(tool, given).await.starts_with("Not allowed"), "{tool}");
        }
        assert!(employee.refused("read_file", json!({ "target": "journal_entry", "file_id": left["id"] })).await.starts_with("Not allowed"));
    });
}

#[test]
fn foreign_money_is_booked_as_the_bank_took_it() {
    run(|| async {
        let bank = Bank::open().await;
        let me = &bank.me;
        let options = me.ok("booking_options", json!({})).await;
        let eur = id(options["currencies"].as_array().unwrap().iter().find(|c| c["code"] == "EUR").unwrap());
        bank.app.create(ADMIN, "/exchange-rates", json!({ "from_currency_id": eur, "to_currency_id": "cur-chf", "rate": "0.95", "valid_date": "2031-01-31" })).await;
        let draft = json!({ "description": "Hotel", "amount": "100", "currency_id": eur, "expense_date": "2031-02-01",
            "content_base64": receipt("hotel"), "file_name": "hotel.pdf" });
        let expense = id(&me.ok("create_expense_draft", draft).await);
        me.ok("approve_expense", json!({ "expense_id": expense, "total": "100" })).await;
        bank.expect(&[("2000", -95)]).await;
        me.ok("record_expense_payment", json!({ "expense_id": expense, "total": "100", "payment_account_id": bank.ledger("1020").await,
            "payment_date": "2031-02-20", "actual_base_amount": "97" })).await;
        bank.expect(&[("2000", 0), ("1020", -97)]).await;
        let shown = me.ok("get_expense", json!({ "expense_id": expense })).await;
        assert_eq!((&shown["status"], shown["receipts"].as_array().unwrap().len()), (&json!("paid"), 1));
    });
}
