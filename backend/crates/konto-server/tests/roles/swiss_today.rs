//! Swiss bookings and figures that depend on today's date: dashboard, reminder
//! fees and the VAT payment. Each account at the edge of a range is used.
use axum::http::Method;
use chrono::{Datelike, Local};
use sea_orm::{ConnectionTrait, Statement};
use serde_json::{json, Value};

use crate::harness::*;

async fn post(app: &App, path: &str, body: Value) -> Value {
    let (status, answer) = app.call(ADMIN, Method::POST, path, Some(body)).await;
    assert!(status.is_success(), "{path}: {status} {answer}");
    answer
}

async fn get(app: &App, path: &str) -> Value {
    app.call(ADMIN, Method::GET, path, None).await.1
}

/// Account number, debit and credit of all lines of an entry.
async fn lines(app: &App, entry: &str) -> Vec<(i32, f64, f64)> {
    let sql = format!(
        "SELECT a.number, l.debit_amount + 0.0 AS d, l.credit_amount + 0.0 AS c \
         FROM journal_lines l JOIN accounts a ON a.id = l.account_id \
         WHERE l.journal_entry_id = '{entry}' ORDER BY a.number"
    );
    let db = &app.state.db;
    let rows = db.query_all(Statement::from_string(db.get_database_backend(), sql)).await.unwrap();
    let line = |r: &sea_orm::QueryResult| {
        (r.try_get("", "number").unwrap(), r.try_get("", "d").unwrap(), r.try_get("", "c").unwrap())
    };
    rows.iter().map(line).collect()
}

async fn account(app: &App, number: i32) -> String {
    let sql = format!("SELECT id FROM accounts WHERE number = {number}");
    let db = &app.state.db;
    let row = db.query_one(Statement::from_string(db.get_database_backend(), sql)).await.unwrap();
    match row {
        Some(row) => row.try_get("", "id").unwrap(),
        None => app.create(ADMIN, "/accounts", json!({ "number": number, "name": "Neu" })).await,
    }
}

/// An open year around today, and a posted entry: account, debit, credit.
async fn books(app: &App, entry: &[(i32, i32, i32)]) -> String {
    let today = Local::now().date_naive();
    app.state.db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    let year = today.year();
    let year = json!({ "name": "now", "start_date": format!("{year}-01-01"), "end_date": format!("{year}-12-31") });
    app.create(ADMIN, "/fiscal-years", year).await;
    let mut input = Vec::new();
    for (number, debit, credit) in entry {
        input.push(json!({ "account_id": account(app, *number).await, "debit_amount": debit, "credit_amount": credit }));
    }
    let entry = json!({ "date": today.to_string(), "description": "Test", "lines": input });
    let entry = post(app, "/journal", entry).await["entry"]["id"].as_str().unwrap().to_string();
    post(app, &format!("/journal/{entry}/post"), json!({})).await;
    entry
}

fn number(value: &Value) -> f64 {
    let text = value.as_str().map(String::from).unwrap_or_else(|| value.to_string());
    text.parse().unwrap_or_else(|_| panic!("{value}"))
}

#[test]
fn the_dashboard_counts_the_same_accounts() {
    run(|| async {
        let app = app().await;
        books(&app, &[
            (999, 1, 0), (1000, 2, 0), (1099, 4, 0), (1100, 8, 0),
            (2999, 0, 1), (3000, 0, 2), (3999, 0, 4), (4000, 16, 0),
            (4999, 32, 0), (5000, 64, 0), (6999, 128, 256), (8999, 256, 0), (9000, 0, 248),
        ])
        .await;
        let stats = get(&app, "/dashboard").await;
        // As in the profit and loss report: by account type, net. 6999 is revenue.
        assert_eq!(number(&stats["revenue_mtd"]), 134.0);
        assert_eq!(number(&stats["expenses_mtd"]), 368.0);
        assert_eq!(number(&stats["cash_balance"]), 6.0);

        let month = Local::now().format("%Y-%m").to_string();
        for (path, sum) in [("revenue", 134.0), ("expenses", 368.0)] {
            let months = get(&app, &format!("/dashboard/monthly-{path}")).await;
            let now = months.as_array().unwrap().iter().find(|m| m["month"] == month);
            assert_eq!(number(&now.unwrap()["amount"]), sum, "{path}");
        }
        let year = Local::now().year();
        let overview = get(&app, &format!("/dashboard/overview?year={year}")).await;
        assert_eq!(number(&overview["total_income"]), 134.0);
        assert_eq!(number(&overview["total_expenses"]), 368.0);
    });
}

#[test]
fn reminder_fees_and_the_flat_rate_vat_payment() {
    run(|| async {
        let app = app().await;
        books(&app, &[(1020, 1, 0), (2800, 0, 1)]).await;
        get(&app, "/settings").await;
        let company = "UPDATE company_settings SET legal_name = 'Muster GmbH', street = 'Musterweg 1', \
                       postal_code = '3000', city = 'Bern', vat_method = 'flat_rate', flat_rate_percentage = 6.2";
        app.state.db.execute_unprepared(company).await.unwrap();
        let contact = json!({ "contact_type": "company", "name1": "Kunde AG", "country": "CH" });
        let contact = app.create(ADMIN, "/contacts", contact).await;
        let today = Local::now().date_naive().to_string();
        let line = json!({ "description": "Work", "quantity": 1, "unit_price": 1000,
                           "account_id": account(&app, 3400).await, "vat_rate_id": "vat-81" });
        let invoice = json!({ "contact_id": contact, "issue_date": today, "due_date": today, "lines": [line] });
        let invoice = app.create(ADMIN, "/invoices", invoice).await;
        post(&app, &format!("/invoices/{invoice}/send"), json!({})).await;

        let levels = get(&app, "/dunning/levels").await;
        let level = levels.as_array().unwrap().iter().find(|l| number(&l["fee_amount"]) == 10.0).unwrap();
        let reminder = json!({ "dunning_level_id": level["id"], "send_email": false });
        let path = format!("/invoices/{invoice}/dunning");
        // Without 8000 and 8590 the fee goes to 3680 of the standard chart.
        for fee_account in [3680, 8000, 8590] {
            account(&app, fee_account).await;
            let sent = post(&app, &path, reminder.clone()).await;
            let entry = sent["journal_entry_id"].as_str().unwrap().to_string();
            // The fee carries the VAT of what the invoice sold.
            let mut booked = lines(&app, &entry).await;
            booked.sort_by_key(|l| l.0);
            assert_eq!(booked, [(1100, 10.0, 0.0), (2200, 0.0, 0.75), (fee_account, 0.0, 9.25)]);
        }

        let bank = json!({ "name": "Main", "bank_name": "Musterbank", "iban": "CH9300762011623852957",
                           "account_id": account(&app, 1020).await, "is_default": true });
        let bank = app.create(ADMIN, "/bank-accounts", bank).await;
        let payment = json!({ "from_date": today, "to_date": today, "payment_date": today, "bank_account_id": bank });
        let paid = post(&app, "/reports/vat/payment", payment).await;
        // 6.2 % of 1091.00, reminder fee included, is paid; the rest of the 81.75 is kept.
        let entry = paid["journal_entry_id"].as_str().unwrap();
        assert_eq!(lines(&app, entry).await, [(1020, 0.0, 67.64), (2200, 81.75, 0.0), (3809, 0.0, 14.11)]);
    });
}
