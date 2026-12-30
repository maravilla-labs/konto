//! The company settings are saved as a whole, together with the audit log.

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};

use crate::harness::{app, run, ADMIN};

fn settings(name: &str, code: &str) -> Value {
    json!({ "legal_name": name, "street": "Beispielweg 1", "postal_code": "10000",
            "city": "Musterstadt", "country": "CH", "vat_method": "effective",
            "eur_payment_code": code, "tax_number": " 11/222/33333 " })
}

#[test]
fn an_unknown_payment_code_changes_nothing() {
    run(|| async {
        let app = app().await;
        let (_, before) = app.call(ADMIN, Method::GET, "/settings", None).await;
        let body = settings("Neue Firma", "other");
        let (status, _) = app.call(ADMIN, Method::PUT, "/settings", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (_, after) = app.call(ADMIN, Method::GET, "/settings", None).await;
        assert_eq!(after, before);
        let (_, log) = app.call(ADMIN, Method::GET, "/audit-log", None).await;
        assert!(!log.to_string().contains("company_settings"), "{log}");

        let body = settings("Neue Firma", "girocode");
        let (status, saved) = app.call(ADMIN, Method::PUT, "/settings", Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["eur_payment_code"], "girocode");
        assert_eq!(saved["tax_number"], "11/222/33333");
        let (_, log) = app.call(ADMIN, Method::GET, "/audit-log", None).await;
        let log = log.to_string();
        assert!(log.contains("company_settings") && log.contains("girocode"), "{log}");
    });
}
