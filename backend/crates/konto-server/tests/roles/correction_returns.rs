//! Corrections of VAT returns that were handed in are kept apart, so that
//! nothing counts twice; and the less common cases of "Correct".

use axum::http::Method;
use chrono::{Datelike, Local};
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};

use crate::bank::Bank;
use crate::correction::{books, dec, expense, input_vat, open, post, refused};
use crate::harness::*;

/// The report of one year.
async fn report(bank: &Bank, year: i32) -> Value {
    let path = format!("/reports/vat?from_date={year}-01-01&to_date={year}-12-31");
    bank.app.call(ADMIN, Method::GET, &path, None).await.1
}

/// Period, kind, taxable amount and VAT of the corrections listed this year.
async fn apart(bank: &Bank) -> Vec<(String, String, String, String)> {
    let text = |v: &Value| v.as_str().unwrap().to_string();
    let amount = |v: &Value| dec(v.as_str().unwrap()).round_dp(2).normalize().to_string();
    report(bank, Local::now().year()).await["prior_corrections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (text(&c["period_from"]), text(&c["kind"]), amount(&c["taxable_amount"]), amount(&c["vat_amount"])))
        .collect()
}

fn row(from: &str, kind: &str, taxable: &str, vat: &str) -> (String, String, String, String) {
    (from.into(), kind.into(), taxable.into(), vat.into())
}

#[test]
fn a_marked_return_is_corrected_apart_however_often() {
    run(|| async {
        let (bank, _) = books().await;
        let year = Local::now().year();
        let (old, from) = (format!("{}-02-01", year - 1), format!("{}-01-01", year - 1));
        let made = expense(&bank, "108.10", &old).await;
        let quarter = json!({ "from_date": from, "to_date": format!("{}-03-31", year - 1), "filed_on": old });
        let marked = post(&bank, "/vat-returns", quarter.clone()).await;
        let why = refused(&bank, "/vat-returns", quarter).await;
        assert!(why.contains("already"), "{why}");

        // Marked, so nothing is asked.
        let path = format!("/expenses/{made}/correction");
        let preview = post(&bank, &format!("{path}/preview"), json!({ "amount": "108.10" })).await;
        assert_eq!(preview["needs_vat_answer"], false, "{preview}");
        assert_eq!(preview["warnings"], json!(["date_vat_filed"]), "{preview}");
        assert_eq!(preview["filed_corrections"][0]["period_from"], from, "{preview}");
        post(&bank, &path, json!({ "amount": "108.10" })).await;

        // The current return is untouched, the old one too.
        assert_eq!(dec(report(&bank, year).await["total_input_vat"].as_str().unwrap()), dec("0"));
        assert_eq!(dec(report(&bank, year - 1).await["total_input_vat"].as_str().unwrap()), dec("8.76"));
        assert_eq!(apart(&bank).await, vec![row(&from, "input", "-8.1", "-0.66")]);
        assert_eq!(bank.balance("1170").await, dec("8.1"));

        // Corrected again: only the whole difference to what was declared.
        post(&bank, &path, json!({ "amount": "216.20" })).await;
        assert_eq!(apart(&bank).await, vec![row(&from, "input", "91.9", "7.44")]);
        assert_eq!(bank.balance("1170").await, dec("16.2"));
        // Cancelled: what was declared for the old period is taken back in full.
        post(&bank, &format!("/expenses/{made}/cancel"), json!({})).await;
        assert_eq!(apart(&bank).await, vec![row(&from, "input", "-108.1", "-8.76")]);
        assert_eq!(bank.balance("1170").await, dec("0"));
        assert_eq!(dec(report(&bank, year).await["total_input_vat"].as_str().unwrap()), dec("0"));

        let id = marked["id"].as_str().unwrap();
        let (status, _) = bank.app.call(ADMIN, Method::DELETE, &format!("/vat-returns/{id}"), None).await;
        assert!(status.is_success());
    });
}

#[test]
fn acquisition_tax_is_corrected() {
    run(|| async {
        let (bank, _) = books().await;
        let year = Local::now().year();
        let today = Local::now().date_naive().to_string();
        let body = json!({ "description": "Licence", "amount": "100", "currency_id": "cur-chf",
            "vat_rate_id": "vat-bz81", "expense_date": today });
        let made = bank.app.create(ADMIN, "/expenses", body).await;
        post(&bank, &format!("/expenses/{made}/approve"), json!({})).await;
        post(&bank, &format!("/expenses/{made}/correction"), json!({ "amount": "200" })).await;
        let now = report(&bank, year).await;
        assert_eq!(dec(now["acquisition_tax"].as_str().unwrap()).round_dp(2), dec("16.2"), "{now}");
        assert_eq!(input_vat(&bank).await, dec("16.2"));
        assert_eq!(bank.balance("2000").await, dec("-200"));
    });
}

/// Under the net tax rate method no input tax is declared: nothing to ask or list.
#[test]
fn the_net_tax_rate_method_has_nothing_to_correct_for_purchases() {
    run(|| async {
        let (bank, _) = books().await;
        let year = Local::now().year();
        bank.app.status(ADMIN, Method::GET, "/settings").await;
        let sql = "UPDATE company_settings SET vat_method = 'flat_rate', flat_rate_percentage = 6.2";
        bank.app.state.db.execute_unprepared(sql).await.unwrap();
        let old = format!("{}-02-01", year - 1);
        let made = expense(&bank, "108.10", &old).await;
        let path = format!("/expenses/{made}/correction");
        let preview = post(&bank, &format!("{path}/preview"), json!({ "amount": "108.10" })).await;
        assert_eq!(preview["needs_vat_answer"], false, "{preview}");
        assert_eq!(preview["filed_corrections"], json!([]), "{preview}");
        assert_eq!(preview["entries"][0]["date"], old, "{preview}");
        post(&bank, &path, json!({ "amount": "108.10" })).await;
        assert_eq!(apart(&bank).await, vec![]);
        assert_eq!(bank.balance("2000").await, dec("-108.1"));
        input_vat(&bank).await;
    });
}

#[test]
fn a_project_expense_warns_and_a_paid_one_is_corrected_twice() {
    run(|| async {
        let (bank, _) = books().await;
        let today = Local::now().date_naive().to_string();
        let project = bank.app.create(ADMIN, "/projects", json!({ "name": "Roof", "language": "de" })).await;
        let body = json!({ "description": "Wood", "amount": "100", "currency_id": "cur-chf",
            "project_id": project, "expense_date": today });
        let made = bank.app.create(ADMIN, "/expenses", body).await;
        post(&bank, &format!("/expenses/{made}/approve"), json!({})).await;
        let money = bank.ledger("1020").await;
        post(&bank, &format!("/expenses/{made}/pay"), json!({ "payment_account_id": money, "payment_date": today })).await;

        let path = format!("/expenses/{made}/correction");
        let preview = post(&bank, &format!("{path}/preview"), json!({ "amount": "90", "bank_paid_new_total": false })).await;
        assert!(preview["warnings"].as_array().unwrap().contains(&json!("project")), "{preview}");
        post(&bank, &path, json!({ "amount": "90", "bank_paid_new_total": false })).await;
        assert_eq!(open(&bank, &made).await, dec("-10"));
        // It was 110 after all: 10 were paid too little.
        post(&bank, &path, json!({ "amount": "110", "bank_paid_new_total": false })).await;
        assert_eq!((open(&bank, &made).await, bank.balance("2000").await), (dec("10"), dec("-10")));
        assert_eq!(bank.balance("1020").await, dec("-100"));
        input_vat(&bank).await;
    });
}

/// Entering late or cancelling must not change a return that was handed in.
#[test]
fn late_and_cancelled_expenses_of_a_marked_return_are_kept_apart() {
    run(|| async {
        let (bank, _) = books().await;
        let year = Local::now().year();
        let (old, from) = (format!("{}-02-01", year - 1), format!("{}-01-01", year - 1));
        let declared = expense(&bank, "100", &old).await;
        let quarter = json!({ "from_date": from, "to_date": format!("{}-03-31", year - 1), "filed_on": old });
        post(&bank, "/vat-returns", quarter).await;
        let total = async |y| dec(report(&bank, y).await["total_input_vat"].as_str().unwrap());

        // Entered late: listed apart, the declared figures stay.
        let body = json!({ "description": "Late", "amount": "216.20", "currency_id": "cur-chf",
            "vat_rate_id": "vat-vm81", "expense_date": old });
        let made = bank.me.ok("create_expense_draft", body).await;
        assert!(made["vat_notice"].as_str().unwrap().contains("handed in"), "{made}");
        let late = made["id"].as_str().unwrap();
        post(&bank, &format!("/expenses/{late}/approve"), json!({})).await;
        assert_eq!((total(year - 1).await, total(year).await), (dec("8.1"), dec("0")));
        assert_eq!(apart(&bank).await, vec![row(&from, "input", "200", "16.2")]);

        // Cancelled, the declared one and the late one.
        for id in [declared.as_str(), late] {
            post(&bank, &format!("/expenses/{id}/cancel"), json!({})).await;
        }
        assert_eq!(total(year - 1).await, dec("8.1"));
        assert_eq!(apart(&bank).await, vec![row(&from, "input", "-100", "-8.1")]);
        assert_eq!((bank.balance("1170").await, bank.balance("2000").await), (dec("0"), dec("0")));
        input_vat(&bank).await;
    });
}

/// The same for sales.
#[test]
fn an_invoice_cancelled_after_its_return_was_handed_in_stays_declared() {
    run(|| async {
        let (bank, _) = books().await;
        let year = Local::now().year();
        let (old, from) = (format!("{}-02-01", year - 1), format!("{}-01-01", year - 1));
        let lines = json!([{ "description": "Work", "quantity": "1", "unit_price": "100",
            "account_id": bank.ledger("3400").await, "vat_rate_id": "vat-81" }]);
        let body = json!({ "contact_id": bank.customer, "issue_date": old, "due_date": old, "lines": lines });
        let invoice = bank.app.create(ADMIN, "/invoices", body).await;
        post(&bank, &format!("/invoices/{invoice}/send"), json!({})).await;
        let quarter = json!({ "from_date": from, "to_date": format!("{}-03-31", year - 1), "filed_on": old });
        post(&bank, "/vat-returns", quarter).await;
        post(&bank, &format!("/invoices/{invoice}/cancel"), json!({})).await;
        let before = report(&bank, year - 1).await;
        assert_eq!(dec(before["total_output_vat"].as_str().unwrap()), dec("8.1"), "{before}");
        assert_eq!(apart(&bank).await, vec![row(&from, "output", "-100", "-8.1")]);
        assert_eq!(bank.balance("1100").await, dec("0"));
    });
}

/// MWSTG Art. 40: the input tax arises when the bill is received.
#[test]
fn a_bill_received_after_its_return_counts_when_it_arrived() {
    run(|| async {
        let (bank, _) = books().await;
        let year = Local::now().year();
        let today = Local::now().date_naive().to_string();
        let (old, from) = (format!("{}-02-01", year - 1), format!("{}-01-01", year - 1));
        let quarter = json!({ "from_date": from, "to_date": format!("{}-03-31", year - 1),
            "filed_on": format!("{}-04-10", year - 1) });
        post(&bank, "/vat-returns", quarter).await;
        let total = async |y| dec(report(&bank, y).await["total_input_vat"].as_str().unwrap());
        let body = |amount: &str, received: &str| json!({ "description": "Late bill", "amount": amount,
            "currency_id": "cur-chf", "vat_rate_id": "vat-vm81", "expense_date": old, "bill_received_on": received });

        // Arrived after the return was handed in: in the figures of that day.
        let made = bank.me.ok("create_expense_draft", body("108.10", &today)).await;
        assert!(made["vat_notice"].as_str().unwrap().contains("received after"), "{made}");
        assert_eq!(made["bill_received_on"], today, "{made}");
        let id = made["id"].as_str().unwrap();
        post(&bank, &format!("/expenses/{id}/approve"), json!({})).await;
        assert_eq!((total(year - 1).await, total(year).await), (dec("0"), dec("8.1")));
        assert_eq!(apart(&bank).await, vec![]);

        // Corrected, then cancelled: still in the figures it is entered in.
        let path = format!("/expenses/{id}/correction");
        let preview = post(&bank, &format!("{path}/preview"), json!({ "amount": "216.20" })).await;
        assert_eq!(preview["filed_corrections"], json!([]), "{preview}");
        post(&bank, &path, json!({ "amount": "216.20" })).await;
        assert_eq!((total(year - 1).await, total(year).await), (dec("0"), dec("16.2")));
        assert_eq!(apart(&bank).await, vec![]);
        post(&bank, &format!("/expenses/{id}/cancel"), json!({})).await;
        assert_eq!((total(year - 1).await, total(year).await), (dec("0"), dec("0")));
        assert_eq!(apart(&bank).await, vec![]);
        assert_eq!((bank.balance("1170").await, bank.balance("2000").await), (dec("0"), dec("0")));

        // Arrived before it was handed in: a correction, as without the date.
        let made = bank.me.ok("create_expense_draft", body("216.20", &old)).await;
        post(&bank, &format!("/expenses/{}/approve", made["id"].as_str().unwrap()), json!({})).await;
        assert_eq!((total(year - 1).await, total(year).await), (dec("0"), dec("0")));
        assert_eq!(apart(&bank).await, vec![row(&from, "input", "200", "16.2")]);
    });
}
