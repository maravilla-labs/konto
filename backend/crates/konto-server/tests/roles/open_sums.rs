//! What customers owe and what is to be paid, as dashboard and reports add it up.

use axum::http::Method;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use crate::harness::*;

async fn get(app: &App, path: &str) -> Value {
    let (status, answer) = app.call(ADMIN, Method::GET, path, None).await;
    assert!(status.is_success(), "{path}: {answer}");
    answer
}

fn number(value: &Value) -> Decimal {
    value.as_str().unwrap_or_else(|| panic!("{value}")).parse().unwrap()
}

fn sum(rows: &Value, field: &str) -> Decimal {
    rows.as_array().unwrap().iter().map(|row| number(&row[field])).sum()
}

#[test]
fn sums_count_what_is_open_in_the_company_currency() {
    run(|| async {
        let app = app().await;
        app.status(ADMIN, Method::GET, "/settings").await;
        app.create(ADMIN, "/exchange-rates", json!({ "from_currency_id": "cur-eur", "to_currency_id": "cur-chf", "rate": "0.95", "valid_date": "2026-01-05" })).await;
        let contact = app.create(ADMIN, "/contacts", json!({ "contact_type": "company", "name1": "Example Ltd" })).await;
        let bank = json!({ "name": "Main", "bank_name": "Example Bank", "iban": "CH9300762011623852957",
                           "currency_id": "cur-chf", "account_id": "acct-1020", "is_default": true });
        let bank = app.create(ADMIN, "/bank-accounts", bank).await;
        let mut ids = vec![];
        for currency in ["cur-chf", "cur-eur"] {
            let line = json!({ "description": "Consulting", "quantity": "1", "unit_price": "100.00" });
            let invoice = json!({ "contact_id": contact, "issue_date": "2026-01-10", "currency_id": currency,
                                  "due_date": "2026-02-09", "lines": [line] });
            let id = app.create(ADMIN, "/invoices", invoice).await;
            app.status(ADMIN, Method::POST, &format!("/invoices/{id}/send")).await;
            ids.push(id);
        }
        let payment = json!({ "amount": "40", "payment_date": "2026-01-20", "bank_account_id": bank });
        let (status, answer) = app.call(ADMIN, Method::POST, &format!("/invoices/{}/payments", ids[0]), Some(payment)).await;
        assert!(status.is_success(), "{answer}");

        // 60 francs left of one invoice, 100 euros of the other.
        let open = Decimal::new(15500, 2);
        assert_eq!(number(&get(&app, "/dashboard").await["total_outstanding"]), open);
        assert_eq!(sum(&get(&app, "/reports/ar-aging").await, "total"), open);
        assert_eq!(sum(&get(&app, "/dashboard/top-outstanding").await, "outstanding_amount"), open);

        let mut body = expense();
        body["expense_date"] = json!("2026-01-05");
        let id = app.create(ADMIN, "/expenses", body).await;
        assert_eq!(sum(&get(&app, "/reports/ap-aging").await, "total"), Decimal::ZERO);
        app.status(ADMIN, Method::POST, &format!("/expenses/{id}/approve")).await;
        assert_eq!(sum(&get(&app, "/reports/ap-aging").await, "total"), Decimal::from(42));
        let each = get(&app, "/open-items/by-currency").await;
        let found: Vec<_> = each.as_array().unwrap().iter()
            .map(|r| (r["currency"].as_str().unwrap(), number(&r["receivable"]), number(&r["payable"])))
            .collect();
        let money = |n: i64| Decimal::from(n);
        assert_eq!(found, [("CHF", money(60), money(42)), ("EUR", money(100), money(0))], "{each}");
    });
}
