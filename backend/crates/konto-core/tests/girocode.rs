//! The SEPA QR code on EUR invoices, read back from the finished PDF.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::german_invoice;
use konto_core::services::invoice_service::{InvoiceService, LineInput};
use konto_core::services::pdf_invoice::PdfInvoiceService;
use konto_core::services::qr_bill::generate_creditor_reference;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

/// A made-up company with euro books and one customer.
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
            legal_name: "Müller & Söhne Beispiel GmbH".into(),
            country: Some("DE".into()),
            default_currency: Some("cur-eur".into()),
            chart: Some("de-04".into()),
            street: Some("Beispielweg 1".into()),
            postal_code: Some("10000".into()),
            city: Some("Musterstadt".into()),
            ..Default::default()
        },
    };
    SetupService::complete_setup(&db, &JwtService::new("test", 60, 60), input).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    db.execute_unprepared("UPDATE company_settings SET register_court = 'Amtsgericht Musterstadt', register_number = 'HRB 1', managing_directors = 'Erika Muster'").await.unwrap();
    db.execute_unprepared("UPDATE company_settings SET vat_number = 'DE000000000'").await.unwrap();
    let day = |m, d| NaiveDate::from_ymd_opt(2027, m, d).unwrap();
    FiscalYearService::create(&db, "2027", day(1, 1), day(12, 31)).await.unwrap();
    db.execute_unprepared(
        "INSERT INTO contacts (id, contact_type, name1, address, postal_code, city, country, language, vat_mode, is_active, \
         created_at, updated_at) VALUES ('customer', 'company', 'Kunde GmbH', 'Weg 2', '20000', 'Ort', 'DE', 'de', 'auto', 1, \
         '2027-01-01 00:00:00', '2027-01-01 00:00:00')",
    )
    .await
    .unwrap();
    db
}

async fn bank(db: &DatabaseConnection, iban: &str, bic: &str) {
    db.execute_unprepared(&format!(
        "DELETE FROM bank_accounts; INSERT INTO bank_accounts (id, name, bank_name, iban, bic, \
         currency_id, is_default, created_at, updated_at) VALUES ('bank', 'Bank', 'Musterbank', \
         '{iban}', '{bic}', 'cur-eur', 1, '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
    ))
    .await
    .unwrap();
}

/// A sent invoice over 1190.00 and its PDF.
async fn invoice(db: &DatabaseConnection) -> (String, Vec<u8>) {
    let day = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
    let line = LineInput {
        description: "Beratung".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(1000),
        vat_rate_id: Some("vat-de19".into()),
        account_id: None,
        discount_percent: None,
    };
    let invoice = InvoiceService::create(
        db, "customer", None, day, day, Some("de".into()), Some("cur-eur".into()), None, None,
        vec![line], None, None, None, None, None,
    )
    .await
    .unwrap();
    german_invoice::set_service_period(db, &invoice.id, Some(day), None).await.unwrap();
    let sent = InvoiceService::send_invoice(db, &invoice.id, "user").await.unwrap();
    let pdf = PdfInvoiceService::generate(db, &sent.id).await.unwrap();
    (sent.invoice_number.unwrap(), pdf)
}

/// What the QR codes in the PDF say, if `pdftoppm` is installed.
fn scan(name: &str, pdf: &[u8]) -> Option<Vec<String>> {
    let dir = std::env::temp_dir().join(format!("konto-giro-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("invoice.pdf"), pdf).unwrap();
    let ran = std::process::Command::new("pdftoppm")
        .args(["-r", "200", "-png"])
        .arg(dir.join("invoice.pdf"))
        .arg(dir.join("page"))
        .status();
    let found = ran.ok().map(|status| {
        assert!(status.success());
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "png") {
                let page = image::open(&path).unwrap().to_luma8();
                let (w, h) = (page.width() as usize, page.height() as usize);
                let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
                    page.get_pixel(x as u32, y as u32).0[0]
                });
                for grid in prepared.detect_grids() {
                    found.push(grid.decode().unwrap().1);
                }
            }
        }
        found
    });
    if std::env::var_os("KONTO_KEEP_PDF").is_none() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    found
}

#[tokio::test]
async fn a_euro_invoice_carries_the_transfer() {
    let db = books().await;
    bank(&db, "DE89370400440532013000", "").await;
    let (number, pdf) = invoice(&db).await;
    let Some(found) = scan("de", &pdf) else { return };
    let expected = format!(
        "BCD\n002\n1\nSCT\n\nMüller & Söhne Beispiel GmbH\nDE89370400440532013000\nEUR1190.00\n\n{}",
        generate_creditor_reference(&number)
    );
    assert_eq!(found, vec![expected]);
}

#[tokio::test]
async fn a_swiss_account_keeps_the_qr_bill_unless_chosen_otherwise() {
    let db = books().await;
    bank(&db, "CH9300762011623852957", "UBSWCHZH80A").await;
    let (_, pdf) = invoice(&db).await;
    let Some(found) = scan("qr-bill", &pdf) else { return };
    assert!(found.len() == 1 && found[0].starts_with("SPC\n"), "{found:?}");

    db.execute_unprepared("UPDATE company_settings SET eur_payment_code = 'girocode'").await.unwrap();
    let (_, pdf) = invoice(&db).await;
    let found = scan("giro", &pdf).unwrap();
    assert!(found[0].starts_with("BCD\n002\n1\nSCT\nUBSWCHZH80A\n"), "{found:?}");

    // Outside the EEA the code needs the BIC, so the QR bill stays.
    bank(&db, "CH9300762011623852957", "").await;
    let (_, pdf) = invoice(&db).await;
    assert!(scan("no-bic", &pdf).unwrap()[0].starts_with("SPC\n"));
}
