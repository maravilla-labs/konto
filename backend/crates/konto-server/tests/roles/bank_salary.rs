//! Salaries paid from the bank, files that are refused, and who may do what.

use axum::http::Method;
use rust_decimal::Decimal;
use serde_json::{json, Value};

use crate::bank::Bank;
use crate::camt::{line, statement, IBAN};
use crate::harness::*;
use crate::mcp::{assistants, Assistant};

/// An approved payroll run for two people and what is paid to each.
async fn payroll(bank: &Bank) -> (String, Vec<Value>) {
    let app = &bank.app;
    bank.me.ok("add_action", json!({ "action": "create_payroll_year", "arguments": { "year": 2031 } })).await;
    for (name, salary) in [("Muster", "6000"), ("Beispiel", "5000")] {
        let person = json!({ "first_name": "Ada", "last_name": name, "ahv_number": "756.1234.5678.97", "date_of_birth": "1990-05-05",
            "street": "Musterweg 2", "postal_code": "3000", "city": "Bern", "iban": IBAN, "employment_start": "2030-01-01",
            "gross_monthly_salary": salary });
        bank.me.ok("add_action", json!({ "action": "create_employee", "arguments": person })).await;
    }
    let (_, run) = app.call(ADMIN, Method::POST, "/payroll-runs", Some(json!({ "month": 2, "year": 2031 }))).await;
    let run = run["id"].as_str().or(run["run"]["id"].as_str()).unwrap_or_else(|| panic!("{run}")).to_string();
    for step in ["calculate", "approve", "generate-payouts"] {
        let (status, answer) = app.call(ADMIN, Method::POST, &format!("/payroll-runs/{run}/{step}"), None).await;
        assert!(status.is_success(), "{step}: {answer}");
    }
    let (_, payouts) = app.call(ADMIN, Method::GET, &format!("/payroll-runs/{run}/payout-entries"), None).await;
    (run, payouts.as_array().unwrap().clone())
}

fn amount(value: &Value) -> Decimal {
    value["amount"].as_str().map_or_else(|| value["amount"].to_string(), String::from).parse().unwrap()
}

#[test]
fn a_wrong_match_becomes_a_salary() {
    run(|| async {
        let bank = Bank::open().await;
        let (run, payouts) = payroll(&bank).await;
        let (one, two) = (amount(&payouts[0]), amount(&payouts[1]));
        let wages = bank.balance("5000").await;
        assert_eq!(wages, Decimal::from(11_000));
        assert_eq!(bank.balance("1020").await, -(one + two));
        let (first, second) = (format!("-{one}"), format!("-{two}"));
        bank.import(&[
            line("2031-02-25", &first, "Ada Muster", "", "LOHN"), line("2031-02-25", &second, "Ada Beispiel", "", "LOHN"),
            line("2031-02-26", &first, "Ada Muster", "", "again"),
        ]).await;

        // Booked as wages by mistake, which then count twice.
        let wrong = json!({ "target_type": "account", "target_id": bank.ledger("5000").await });
        let twice = bank.me.ok("find_bank_transactions", json!({})).await["data"].as_array().unwrap().iter()
            .find(|t| t["transaction_date"] == "2031-02-26").unwrap()["id"].clone();
        assert_eq!(bank.reconcile(&second, wrong).await, None);
        assert_eq!(bank.balance("5000").await, wages + two);
        bank.undo(&second).await;
        assert_eq!(bank.balance("5000").await, wages);

        let salary = |payout: &Value| json!({ "target_type": "payout", "target_id": payout["id"] });
        assert_eq!(bank.suggested(&second).await[0]["target_type"], "payout");
        assert_eq!(bank.reconcile(&second, salary(&payouts[1])).await, None);
        let run_path = format!("/payroll-runs/{run}");
        let status = || async { bank.app.call(ADMIN, Method::GET, &run_path, None).await.1 };
        let of = |v: Value| v["status"].as_str().or(v["run"]["status"].as_str()).unwrap().to_string();
        assert_eq!(of(status().await), "approved");
        let matches = json!({ "items": [
            { "transaction_id": twice, "target_type": "payout", "target_id": payouts[1]["id"] }] });
        let refused = bank.me.ok("reconcile_bank", matches).await;
        assert!(refused["results"][0]["reason"].as_str().unwrap().contains("already matched"), "{refused}");
        let mut item = salary(&payouts[0]);
        item["transaction_id"] = twice.clone();
        bank.me.ok("reconcile_bank", json!({ "items": [item] })).await;
        assert_eq!(of(status().await), "paid");
        // The run had taken the money from the bank, so nothing moves.
        assert_eq!((bank.balance("1020").await, bank.balance("5000").await), (-(one + two), wages));

        bank.undo(&second).await;
        assert_eq!(of(status().await), "approved");
        let (_, now) = bank.app.call(ADMIN, Method::GET, &format!("{run_path}/payout-entries"), None).await;
        let of_two = now.as_array().unwrap().iter().find(|p| p["id"] == payouts[1]["id"]).unwrap();
        assert_eq!(of_two["status"], "pending");
    });
}

#[test]
fn a_whole_run_from_another_account() {
    run(|| async {
        let bank = Bank::open().await;
        let (run, payouts) = payroll(&bank).await;
        let total = payouts.iter().map(amount).sum::<Decimal>();
        let body = json!({ "name": "Second", "bank_name": "Musterbank", "iban": "CH5604835012345678009",
                           "currency_id": "cur-chf", "account_id": bank.ledger("1000").await, "is_default": false });
        bank.app.create(ADMIN, "/bank-accounts", body).await;
        let out = format!("-{total}");
        bank.me.ok("import_bank_statement", json!({ "xml": statement("CH5604835012345678009", &[line("2031-02-25", &out, "", "", "Salaries")]) })).await;
        assert_eq!(bank.reconcile(&out, json!({ "target_type": "payroll_run", "target_id": run })).await, None);
        assert_eq!((bank.balance("1020").await, bank.balance("1000").await), (Decimal::ZERO, -total));
        // An accountant reads payroll, but may not change it, also not from here.
        let accountant = assistants(&bank.app).await(ACCOUNTANT);
        let undo = json!({ "transaction_id": bank.transaction(&out).await, "bank_amount": out });
        let refused = accountant.refused("undo_bank_match", undo).await;
        assert!(refused.contains("ask an administrator"), "{refused}");
        bank.undo(&out).await;
        assert_eq!((bank.balance("1020").await, bank.balance("1000").await), (-total, Decimal::ZERO));

        let item = json!({ "transaction_id": bank.transaction(&out).await, "target_type": "payroll_run", "target_id": run });
        let refused = accountant.ok("reconcile_bank", json!({ "items": [item] })).await;
        assert!(refused["results"][0]["reason"].as_str().unwrap().contains("ask an administrator"), "{refused}");
    });
}

#[test]
fn files_that_do_not_fit_are_refused() {
    run(|| async {
        let bank = Bank::open().await;
        let good = statement(IBAN, &[line("2031-02-10", "80.00", "Example GmbH", "", "One"), line("2031-02-11", "20.00", "", "", "Two")]);
        let refused = |xml: String| { let me = &bank.me; async move { me.refused("import_bank_statement", json!({ "xml": xml })).await } };
        assert!(refused(good.replace(IBAN, "CH5604835012345678009")).await.contains("CH5604835012345678009"));
        assert!(refused(good.replace("80.00", "81.00")).await.contains("not complete"));
        assert!(refused(good[..good.len() - 40].to_string()).await.contains("not a valid XML"));
        assert!(refused(good.replace("CHF", "EUR")).await.contains("EUR"));
        assert!(refused("<html>camt.053</html>".into()).await.contains("camt.053"));
        assert_eq!(bank.me.ok("find_bank_transactions", json!({})).await["total"], 0);

        // Not booked by the bank yet, and without balances.
        let mut open = good.replace("<Cd>BOOK</Cd>", "<Cd>PDNG</Cd>");
        while let (Some(from), Some(to)) = (open.find("<Bal>"), open.find("</Bal>")) {
            open.replace_range(from..to + 6, "");
        }
        let answer = bank.me.ok("import_bank_statement", json!({ "xml": open })).await;
        assert_eq!(answer["imported_count"], 0);
        assert!(answer["statements"][0]["balances"].as_str().unwrap().contains("not in the file"));

        // Several hundred, twice in one zip file with what macOS adds.
        let days: Vec<String> = (0..600).map(|i| format!("2031-{:02}-{:02}", i / 100 + 1, i % 28 + 1)).collect();
        let many: Vec<_> = days.iter().map(|d| line(d, "1.00", "Example GmbH", "", "Coffee")).collect();
        let xml = statement(IBAN, &many);
        let zipped = zip(&[("a.xml", &xml), ("__MACOSX/a.xml", "x"), ("b.xml", &good), ("readme.txt", "x")]);
        let path = "/bank-transactions/import";
        let (status, answer) = bank.app.upload_bytes(ACCOUNTANT, path, "all.zip", &zipped).await;
        assert!(status.is_success(), "{answer}");
        assert_eq!(answer["imported_count"], 602, "{answer}");
        let (_, answer) = bank.app.upload_bytes(ACCOUNTANT, path, "all.zip", &zipped).await;
        assert_eq!((&answer["imported_count"], &answer["skipped_count"]), (&json!(0), &json!(602)));
    });
}

fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in files {
        archive.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

#[test]
fn only_who_may_keep_the_books_reconciles() {
    run(|| async {
        let bank = Bank::open().await;
        bank.import(&[line("2031-02-10", "80.00", "Example GmbH", "", "")]).await;
        let tx = bank.transaction("80").await;
        let body = json!({ "name": "Reader", "read_only": true });
        let (_, made) = bank.app.call(ADMIN, Method::POST, "/api-keys", Some(body)).await;
        let reader = Assistant { address: bank.me.address.clone(), token: made["key"].as_str().unwrap().into() };
        let of = assistants(&bank.app).await;
        let calls = [
            ("reconcile_bank", json!({ "items": [{ "transaction_id": tx, "target_type": "ignore" }] })),
            ("undo_bank_match", json!({ "transaction_id": tx, "bank_amount": "80" })),
            ("import_bank_statement", json!({ "xml": statement(IBAN, &[line("2031-02-10", "9.00", "", "", "")]) })),
        ];
        for (tool, given) in calls {
            for who in [&reader, &of(EMPLOYEE), &of(AUDITOR)] {
                assert!(who.refused(tool, given.clone()).await.starts_with("Not allowed"), "{tool}");
            }
        }
        for tool in ["bank_status", "find_bank_transactions"] {
            reader.ok(tool, json!({})).await;
            assert!(of(EMPLOYEE).refused(tool, json!({})).await.starts_with("Not allowed"), "{tool}");
        }
        assert_eq!(bank.suggested("80").await.len(), 0);
    });
}
