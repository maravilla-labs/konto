//! Services whose place is abroad (box 221) and revenue without a VAT code.

use axum::body::Body;
use axum::http::{header, Method, Request};
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};

use crate::bank::Bank;
use crate::harness::*;

async fn sell(bank: &Bank, price: &str, rate: Option<&str>) {
    let mut line = json!({ "description": "Work", "quantity": "1", "unit_price": price,
        "account_id": bank.ledger("3400").await });
    if let Some(rate) = rate {
        line["vat_rate_id"] = json!(rate);
    }
    let body = json!({ "contact_id": bank.customer, "issue_date": "2031-02-01", "due_date": "2031-03-03", "lines": [line] });
    let invoice = bank.app.create(ADMIN, "/invoices", body).await;
    let (status, sent) = bank.app.call(ADMIN, Method::POST, &format!("/invoices/{invoice}/send"), None).await;
    assert!(status.is_success(), "{sent}");
}

fn amount(value: &Value) -> f64 {
    value.as_str().unwrap().parse().unwrap()
}

#[test]
fn services_abroad_go_to_box_221_and_uncoded_revenue_is_listed() {
    run(|| async {
        let bank = Bank::open().await;
        sell(&bank, "100", Some("vat-abroad0")).await;
        sell(&bank, "50", Some("vat-ex0")).await;
        sell(&bank, "30", None).await;
        let path = "/reports/vat?from_date=2031-01-01&to_date=2031-03-31";
        let report = bank.app.call(ADMIN, Method::GET, path, None).await.1;
        assert_eq!((amount(&report["supplies_abroad"]), amount(&report["supplies_to_foreign"])), (100.0, 50.0), "{report}");
        assert_eq!(report["without_code"].as_array().unwrap().len(), 1, "{report}");
        assert_eq!(amount(&report["without_code"][0]["amount"]), 30.0, "{report}");

        let said = bank.me.ok("report", json!({ "report": "vat", "from_date": "2031-01-01", "to_date": "2031-03-31" })).await;
        assert!(said.to_string().contains("without_code"), "{said}");

        // The XML export fills both boxes from the codes.
        bank.app.status(ADMIN, Method::GET, "/settings").await;
        let sql = "UPDATE company_settings SET vat_number = 'CHE-123.456.789 MWST'";
        bank.app.state.db.execute_unprepared(sql).await.unwrap();
        let body = json!({ "from_date": "2031-01-01", "to_date": "2031-03-31", "type_of_submission": 1,
            "total_consideration": "150" });
        let request = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/reports/vat/xml")
            .header(header::AUTHORIZATION, format!("Bearer {}", bank.app.token(ADMIN)))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, bytes) = bank.app.send(request).await;
        let xml = String::from_utf8_lossy(&bytes);
        assert!(status.is_success(), "{xml}");
        assert!(xml.contains("suppliesAbroad>100") && xml.contains("suppliesToForeignCountries>50"), "{xml}");

        // A company's own code for this is not doubled.
        let db = &bank.app.state.db;
        db.execute_unprepared("UPDATE vat_rates SET id = 'own', code = 'AUS' WHERE id = 'vat-abroad0'").await.ok();
        db.execute_unprepared(konto_migration::SERVICES_ABROAD_SQL).await.unwrap();
        let rates = bank.app.call(ADMIN, Method::GET, "/vat-rates", None).await.1;
        let abroad = rates.as_array().unwrap().iter().filter(|r| r["vat_category"] == "zero_abroad").count();
        assert_eq!(abroad, 1, "{rates}");
    });
}
