//! XRechnung and ZUGFeRD of made-up invoices. With KONTO_EINVOICE_OUT set the
//! files are written there, to be checked with the KoSIT validator.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::services::credit_note_service::{CreditNoteService, LineInput as CreditLine};
use konto_core::services::einvoice::{self, issue, Profile};
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::{InvoiceService, LineInput};
use konto_core::services::issued_document_service::{self, Document};
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

fn out(name: &str, data: &[u8]) {
    if let Ok(folder) = std::env::var("KONTO_EINVOICE_OUT") {
        std::fs::write(std::path::Path::new(&folder).join(name), data).unwrap();
    }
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

fn line(text: &str, quantity: &str, price: &str, rate: &str, discount: Option<i64>) -> LineInput {
    LineInput {
        description: text.into(),
        quantity: quantity.parse().unwrap(),
        unit_price: price.parse().unwrap(),
        vat_rate_id: Some(rate.into()),
        account_id: None,
        discount_percent: discount.map(Decimal::from),
    }
}

async fn sent(db: &DatabaseConnection, contact: &str, lines: Vec<LineInput>) -> String {
    let id = InvoiceService::create(
        db, contact, None, day(2, 1), day(3, 1), Some("de".into()), Some("cur-eur".into()), None,
        None, lines, None, None, None, None, None,
    )
    .await
    .unwrap()
    .id;
    db.execute_unprepared(&format!("UPDATE invoices SET service_date = '2027-01-29' WHERE id = '{id}'"))
        .await
        .unwrap();
    InvoiceService::send_invoice(db, &id, "user").await.unwrap();
    id
}

#[tokio::test]
async fn issued_invoices_have_an_xrechnung_and_a_zugferd_pdf() {
    let db = books().await;
    let cases = [
        ("mixed", "home", vec![
            line("Beratung\nim Januar", "7.5", "99.99", "vat-de19", Some(10)),
            line("Buch", "3", "12.35", "vat-de7", None),
        ]),
        ("reverse", "eu", vec![line("Software-Entwicklung", "1", "1000", "vat-rc0", None)]),
        ("goods", "eu", vec![line("Ware", "2", "100", "vat-de-eul", None)]),
        ("export", "abroad", vec![line("Ware", "1", "100", "vat-ex0", None)]),
        ("cents", "home", (0..30).map(|_| line("Kleinteil", "1", "0.03", "vat-de19", None)).collect()),
        ("outside", "abroad", vec![line("Beratung", "1", "100", "vat-de-drittland", None)]),
    ];
    for (name, contact, lines) in cases {
        let id = sent(&db, contact, lines).await;
        let xml = issue::invoice_xml(&db, &id, Profile::XRechnung).await.unwrap();
        out(&format!("{name}.xml"), xml.as_bytes());
        let read = einvoice::read(xml.as_bytes()).unwrap();
        assert_eq!(read.seller.name, "Muster GmbH");

        // The PDF carries the same invoice in the ZUGFeRD profile.
        let pdf = issued_document_service::pdf(&db, Document::Invoice, &id, false).await.unwrap();
        out(&format!("{name}.pdf"), &pdf);
        let inside = einvoice::read(&pdf).unwrap();
        assert_eq!((inside.number, inside.gross_total), (read.number.clone(), read.gross_total));
        out(&format!("{name}-zugferd.xml"), issue::invoice_xml(&db, &id, Profile::Zugferd).await.unwrap().as_bytes());
    }
    let found = db
        .query_one(Statement::from_string(db.get_database_backend(), "SELECT account_id FROM invoice_lines LIMIT 1".to_string()))
        .await
        .unwrap()
        .unwrap();
    let account: String = found.try_get_by_index(0).unwrap();
    let note = CreditNoteService::create(
        &db, "home", None, day(2, 5), Some("cur-eur".into()), None,
        vec![CreditLine {
            description: "Nachlass".into(),
            quantity: Decimal::ONE,
            unit_price: Decimal::from(20),
            vat_rate_id: Some("vat-de19".into()),
            account_id: account.clone(),
        }],
        None,
    )
    .await
    .unwrap();
    CreditNoteService::issue(&db, &note.id, "user").await.unwrap();
    let xml = issue::credit_note_xml(&db, &note.id, Profile::XRechnung).await.unwrap();
    out("credit.xml", xml.as_bytes());
    assert_eq!(einvoice::read(xml.as_bytes()).unwrap().type_code, "381");

    // Without the customer's e-mail address there is no XRechnung, but still a PDF.
    let id = sent(&db, "home", vec![line("Beratung", "1", "100", "vat-de19", None)]).await;
    db.execute_unprepared("UPDATE contacts SET email = NULL").await.unwrap();
    let refused = issue::invoice_xml(&db, &id, Profile::XRechnung).await.unwrap_err();
    assert!(refused.to_string().contains("[customer_email]"), "{refused}");
}
