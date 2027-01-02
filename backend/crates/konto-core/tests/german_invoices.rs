//! What a German invoice needs before it is issued, and what it says.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::german_invoice;
use konto_core::services::invoice_service::{InvoiceService, LineInput};
use konto_core::services::pdf_invoice::PdfInvoiceService;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const REGISTER: &str = "UPDATE company_settings SET register_court = 'Amtsgericht Musterstadt', \
                        register_number = 'HRB 1', managing_directors = 'Erika Muster'";

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

/// A company that has not entered its tax number yet, and two bare customers.
async fn books() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    let input = SetupInput {
        admin_email: "admin@example.com".into(),
        admin_password: "Test-Pass-123".into(),
        admin_full_name: "Erika Muster".into(),
        admin_language: "de".into(),
        company: CompanyInput {
            legal_name: "Muster GmbH".into(),
            street: Some("Beispielweg 1".into()),
            postal_code: Some("10000".into()),
            city: Some("Musterstadt".into()),
            country: Some("DE".into()),
            default_currency: Some("cur-eur".into()),
            chart: Some("de-04".into()),
            ..Default::default()
        },
    };
    SetupService::complete_setup(&db, &JwtService::new("test", 60, 60), input).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    FiscalYearService::create(&db, "2027", day(1, 1), day(12, 31)).await.unwrap();
    for (id, country) in [("home", "DE"), ("abroad", "FR")] {
        db.execute_unprepared(&format!(
            "INSERT INTO contacts (id, contact_type, name1, country, language, vat_mode, is_active, \
             created_at, updated_at) VALUES ('{id}', 'company', 'Kunde', '{country}', 'de', 'auto', 1, \
             '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
        ))
        .await
        .unwrap();
    }
    db
}

async fn draft(db: &DatabaseConnection, contact: &str, net: i64, rate: Option<&str>) -> String {
    let line = LineInput {
        description: "Beratung".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(net),
        vat_rate_id: rate.map(Into::into),
        account_id: None,
        discount_percent: None,
    };
    InvoiceService::create(
        db, contact, None, day(2, 1), day(3, 1), Some("de".into()), Some("cur-eur".into()), None,
        None, vec![line], None, None, None, None, None,
    )
    .await
    .unwrap()
    .id
}

/// The keys of what is missing, or nothing if the invoice was issued.
async fn issue(db: &DatabaseConnection, id: &str) -> Vec<String> {
    match InvoiceService::send_invoice(db, id, "user").await {
        Ok(_) => Vec::new(),
        Err(e) => {
            let text = e.to_string();
            assert!(text.starts_with("This invoice cannot be issued yet."), "{text}");
            text.split('[').skip(1).map(|p| p.split(']').next().unwrap().to_string()).collect()
        }
    }
}

#[tokio::test]
async fn an_invoice_is_issued_only_when_it_is_complete() {
    let db = books().await;
    let id = draft(&db, "home", 1000, None).await;
    assert_eq!(issue(&db, &id).await, ["company_register", "tax_id", "customer_address", "delivery_date", "vat_rate"]);

    let id = draft(&db, "home", 1000, Some("vat-de19")).await;
    db.execute_unprepared(REGISTER).await.unwrap();
    db.execute_unprepared("UPDATE company_settings SET tax_number = '11/222/33333'").await.unwrap();
    db.execute_unprepared("UPDATE contacts SET address = 'Weg 2', postal_code = '20000', city = 'Ort'")
        .await
        .unwrap();
    assert!(german_invoice::set_service_period(&db, &id, Some(day(1, 31)), Some(day(1, 1))).await.is_err());
    german_invoice::set_service_period(&db, &id, Some(day(1, 1)), Some(day(1, 31))).await.unwrap();
    assert_eq!(issue(&db, &id).await, Vec::<String>::new());

    // A customer abroad who owes the tax: both VAT IDs.
    let id = draft(&db, "abroad", 500, Some("vat-rc0")).await;
    german_invoice::set_service_period(&db, &id, Some(day(1, 31)), None).await.unwrap();
    assert_eq!(issue(&db, &id).await, ["own_vat_id", "customer_vat_id"]);

    // Up to EUR 250 no delivery date and no tax number are needed.
    let id = draft(&db, "home", 100, Some("vat-de19")).await;
    assert_eq!(issue(&db, &id).await, Vec::<String>::new());

    db.execute_unprepared("UPDATE company_settings SET vat_method = 'exempt'").await.unwrap();
    let id = draft(&db, "home", 100, Some("vat-de19")).await;
    assert_eq!(issue(&db, &id).await, ["small_business"]);
}

/// The text of a PDF, if `pdftotext` is installed.
fn pdf_text(pdf: &[u8]) -> Option<String> {
    let path = std::env::temp_dir().join(format!("konto-german-{}.pdf", std::process::id()));
    std::fs::write(&path, pdf).unwrap();
    let out = std::process::Command::new("pdftotext").arg("-layout").arg(&path).arg("-").output();
    std::fs::remove_file(&path).unwrap();
    out.ok().map(|o| String::from_utf8(o.stdout).unwrap())
}

#[tokio::test]
async fn the_paper_shows_the_tax_number_the_date_and_the_reason() {
    let db = books().await;
    db.execute_unprepared("UPDATE company_settings SET tax_number = '11/222/33333'").await.unwrap();
    db.execute_unprepared(
        "UPDATE company_settings SET vat_method = 'exempt'; \
         UPDATE contacts SET address = 'Weg 2', postal_code = '20000', city = 'Ort'",
    )
    .await
    .unwrap();
    db.execute_unprepared(REGISTER).await.unwrap();
    let id = draft(&db, "home", 1234, Some("vat-de-ku")).await;
    german_invoice::set_service_period(&db, &id, Some(day(1, 1)), Some(day(1, 31))).await.unwrap();
    assert_eq!(issue(&db, &id).await, Vec::<String>::new());
    let pdf = PdfInvoiceService::generate(&db, &id).await.unwrap();
    let Some(text) = pdf_text(&pdf) else { return };
    for part in ["Steuernummer", "11/222/33333", "Leistungsdatum", "01.01.2027 – 31.01.2027", "§ 19 UStG", "1.234,00", "Amtsgericht Musterstadt, HRB 1", "Geschäftsführung: Erika Muster"] {
        assert!(text.contains(part), "{part} is missing in:\n{text}");
    }
    assert!(!text.contains("MWST"), "{text}");
}

#[tokio::test]
async fn logged_time_is_invoiced_with_19_percent() {
    let db = books().await;
    for contact in ["home", "abroad"] {
        let rate = konto_core::services::vat_resolution_service::VatResolutionService::sales_rate(&db, contact, None);
        assert_eq!(rate.await.unwrap().as_deref(), Some("vat-de19"));
    }
}
