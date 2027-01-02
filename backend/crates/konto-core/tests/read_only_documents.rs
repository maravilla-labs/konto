//! A read-only Konto hands out documents that German books would keep on first
//! download, without keeping them. In a binary of its own, because the switch
//! holds for the whole process.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::{InvoiceService, LineInput};
use konto_core::services::issued_document_service::{self, Document};
use konto_core::services::read_only;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_core::services::german_invoice;
use konto_db::entities::issued_document;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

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
    db.execute_unprepared(
        "UPDATE company_settings SET register_court = 'Amtsgericht Musterstadt', register_number = 'HRB 1', \
         managing_directors = 'Erika Muster', vat_number = 'DE123456789', tax_number = '00/000/00000', \
         phone = '+49 30 0000000', email = 'rechnung@muster.example'; \
         INSERT INTO bank_accounts (id, name, bank_name, iban, currency_id, is_default, account_id, created_at, updated_at) \
         SELECT 'bank', 'Konto', 'Beispielbank', 'DE89 3704 0044 0532 0130 00', 'cur-eur', 1, id, '2027-01-01 00:00:00', \
         '2027-01-01 00:00:00' FROM accounts WHERE number = 1200 OR number = 1800 LIMIT 1",
    )
    .await
    .unwrap();
    for (id, country, vat) in [("home", "DE", ""), ("eu", "FR", "FR00000000000"), ("abroad", "US", "")] {
        db.execute_unprepared(&format!(
            "INSERT INTO contacts (id, contact_type, name1, address, postal_code, city, country, language, email, \
             vat_number, vat_mode, is_active, created_at, updated_at) VALUES ('{id}', 'company', 'Kunde & Co <{id}>', \
             'Weg 2', '20000', 'Ort', '{country}', 'de', 'buchhaltung@kunde.example', NULLIF('{vat}', ''), 'auto', 1, \
             '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
        ))
        .await
        .unwrap();
    }
    db
}

#[tokio::test]
async fn a_download_keeps_nothing() {
    let db = books().await;
    let line = LineInput {
        description: "Beratung".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(100),
        vat_rate_id: Some("vat-de19".into()),
        account_id: None,
        discount_percent: None,
    };
    let invoice = InvoiceService::create(
        &db, "home", None, day(1, 10), day(1, 20), None, Some("cur-eur".into()), None, None, vec![line], None,
        None, None, None, None,
    )
    .await
    .unwrap();
    german_invoice::set_service_period(&db, &invoice.id, Some(day(1, 10)), None).await.unwrap();
    InvoiceService::send_invoice(&db, &invoice.id, "user").await.unwrap();
    // As for a document whose PDF could not be kept when it was issued.
    let guards = "SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'issued_documents'";
    let query = Statement::from_string(db.get_database_backend(), guards);
    for row in db.query_all(query).await.unwrap() {
        let name: String = row.try_get("", "name").unwrap();
        db.execute_unprepared(&format!("DROP TRIGGER {name}")).await.unwrap();
    }
    issued_document::Entity::delete_many().exec(&db).await.unwrap();

    read_only::turn_on();
    for kind in [Document::Invoice, Document::InvoiceXml] {
        let file = issued_document_service::pdf(&db, kind, &invoice.id, false).await.unwrap();
        assert!(!file.is_empty());
    }
    assert_eq!(issued_document::Entity::find().count(&db).await.unwrap(), 0);
}
