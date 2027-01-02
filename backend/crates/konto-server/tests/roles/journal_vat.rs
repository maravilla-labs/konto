//! Journal drafts from assistants that name a VAT rate.

use axum::http::Method;
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};

use crate::bank::{Bank, id};
use crate::harness::*;

async fn input_vat(bank: &Bank) -> (String, String) {
    let (status, report) = bank.app.call(ADMIN, Method::GET, "/reports/vat?from_date=2031-01-01&to_date=2031-03-31", None).await;
    assert!(status.is_success(), "{report}");
    (report["total_input_taxable"].as_str().unwrap().into(), report["total_input_vat"].as_str().unwrap().into())
}

#[test]
fn a_rate_needs_its_vat_line() {
    run(|| async {
        let bank = Bank::open().await;
        let me = &bank.me;
        let options = me.ok("booking_options", json!({})).await;
        let rate = id(options["vat_rates"].as_array().unwrap().iter().find(|r| r["id"] == "vat-vm81").unwrap());
        let (cost, vat, money) = (bank.ledger("6500").await, bank.ledger("1170").await, bank.ledger("1020").await);
        let line = |account: &str, debit: &str, credit: &str| json!({ "account_id": account, "debit_amount": debit, "credit_amount": credit });
        let rated = |account: &str, debit: &str| {
            let mut line = line(account, debit, "0");
            line["vat_rate_id"] = json!(rate);
            line
        };
        let draft = |lines: Vec<Value>| json!({ "date": "2031-02-01", "description": "Office", "lines": lines });

        // The receipt total on the line with the rate would claim 8.76 and book nothing.
        let wrong = [
            vec![rated(&cost, "108.10"), line(&money, "0", "108.10")],
            vec![rated(&cost, "100"), line(&vat, "8.00", "0"), line(&money, "0", "108.00")],
            vec![rated(&cost, "100"), rated(&vat, "8.10"), line(&money, "0", "108.10")],
        ];
        for lines in wrong {
            let why = me.refused("create_journal_draft", draft(lines)).await;
            assert!(why.contains("vat_rate_id"), "{why}");
        }
        assert_eq!(me.ok("find_journal_entries", json!({ "search": "Office" })).await["total"], 0);
        assert_eq!(input_vat(&bank).await, ("0".into(), "0".into()));

        let right = draft(vec![rated(&cost, "100.00"), line(&vat, "8.10", "0"), line(&money, "0", "108.10")]);
        let made = me.ok("create_journal_draft", right).await;
        me.ok("post_journal_entry", json!({ "entry_id": made["entry"]["id"], "total": "108.10" })).await;
        let (taxable, tax) = input_vat(&bank).await;
        assert_eq!((taxable.parse::<f64>().unwrap(), tax.parse::<f64>().unwrap()), (100.0, 8.1));
        assert_eq!(bank.balance("1170").await.to_string(), "8.1");
    });
}

#[test]
fn reduced_input_rates_exist_once() {
    run(|| async {
        let bank = Bank::open().await;
        let db = &bank.app.state.db;
        let count = async || {
            let rows = bank.me.ok("booking_options", json!({})).await;
            let rows = rows["vat_rates"].as_array().unwrap().clone();
            ["2.6", "3.8"].map(|rate| rows.iter().filter(|r| {
                r["vat_type"] == "input" && r["vat_category"] == "standard" && r["rate"].to_string().contains(rate)
            }).count())
        };
        assert_eq!(count().await, [1, 1]);
        // A company that made its own gets no second one.
        db.execute_unprepared("UPDATE vat_rates SET id = 'own', code = 'MINE' WHERE id = 'vat-vm26'").await.unwrap();
        db.execute_unprepared(konto_migration::REDUCED_INPUT_VAT_SQL).await.unwrap();
        assert_eq!(count().await, [1, 1]);
    });
}
