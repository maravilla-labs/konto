//! Received e-invoices: both XML syntaxes and the XML inside a PDF, and what
//! they turn into. All data is made up.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use konto_core::auth::jwt::JwtService;
use konto_core::services::einvoice::{self, receive::receive};
use konto_core::services::expense_receipt_service::ExpenseReceiptService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_core::services::storage::local::LocalStorage;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const UBL: &str = include_str!("einvoices/ubl.xml");
const CII: &str = include_str!("einvoices/cii.xml");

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
            country: Some("DE".into()),
            default_currency: Some("cur-eur".into()),
            chart: Some("de-04".into()),
            ..Default::default()
        },
    };
    SetupService::complete_setup(&db, &JwtService::new("test", 60, 60), input).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    let day = |m, d| chrono::NaiveDate::from_ymd_opt(2027, m, d).unwrap();
    FiscalYearService::create(&db, "2027", day(1, 1), day(12, 31)).await.unwrap();
    db
}

async fn rows(db: &DatabaseConnection, sql: &str) -> Vec<String> {
    let statement = Statement::from_string(db.get_database_backend(), sql.to_string());
    let found = db.query_all(statement).await.unwrap();
    found.iter().map(|r| r.try_get_by_index::<String>(0).unwrap()).collect()
}

/// The XML as a ZUGFeRD file carries it: attached inside a PDF.
fn pdf_with(xml: &str) -> Vec<u8> {
    use lopdf::{dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.7");
    let mut stream = Stream::new(dictionary! { "Type" => "EmbeddedFile" }, xml.as_bytes().to_vec());
    stream.compress().unwrap();
    let file = doc.add_object(stream);
    let spec = doc.add_object(dictionary! {
        "Type" => "Filespec", "F" => Object::string_literal("factur-x.xml"),
        "EF" => dictionary! { "F" => file },
    });
    let pages = doc.add_object(dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages, "AF" => vec![spec.into()] });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

#[test]
fn both_syntaxes_and_the_pdf_read_the_same() {
    for data in [UBL.as_bytes().to_vec(), CII.as_bytes().to_vec(), pdf_with(CII)] {
        let invoice = einvoice::read(&data).unwrap();
        assert_eq!((invoice.number.as_str(), invoice.currency.as_str()), ("RE-77", "EUR"));
        assert_eq!(invoice.seller.name, "Lieferant Beispiel GmbH");
        assert_eq!(invoice.seller.vat_id.as_deref(), Some("DE000000001"));
        assert_eq!(invoice.issue_date.to_string(), "2027-02-03");
        assert_eq!(invoice.gross_total, "172.50".parse::<Decimal>().unwrap());
        assert_eq!(invoice.taxes.len(), 2);
        assert_eq!(invoice.lines.len(), 2);
        assert_eq!(invoice.iban.as_deref(), Some("DE89370400440532013000"));
    }
    assert!(einvoice::read(b"<!DOCTYPE x [<!ENTITY a 'b'>]><Invoice/>").is_err());
    assert!(einvoice::read(b"<Order/>").is_err());
}

#[tokio::test]
async fn an_einvoice_becomes_an_expense_with_each_rate() {
    let db = books().await;
    let folder = std::env::temp_dir().join(format!("konto-einvoice-{}", std::process::id()));
    let storage = LocalStorage::new(folder.to_str().unwrap());
    let received = receive(&db, &storage, "rechnung.xml", CII.as_bytes(), "user").await.unwrap();
    assert_eq!(received.warnings, Vec::<&str>::new());
    // Once entered it is not entered again, in whichever syntax.
    assert!(receive(&db, &storage, "rechnung.xml", UBL.as_bytes(), "user").await.is_err());

    ExpenseService::approve(&db, &received.expense_id, Some("DE89370400440532013000"), "user").await.unwrap();
    let booked = rows(
        &db,
        "SELECT a.number || ' ' || CAST(printf('%.2f', l.debit_amount - l.credit_amount) AS TEXT) FROM journal_lines l \
         JOIN accounts a ON a.id = l.account_id ORDER BY a.number, l.debit_amount",
    )
    .await;
    assert_eq!(booked, ["1401 3.50", "1406 19.00", "3300 -172.50", "6300 50.00", "6300 100.00"]);
    // Booked in German books, its files stay; the expense cannot go either.
    let files = ExpenseReceiptService::list_by_expense(&db, &received.expense_id).await.unwrap();
    assert!(ExpenseReceiptService::delete(&db, &storage, &files[0].id).await.is_err());
    assert!(ExpenseService::delete(&db, &received.expense_id).await.is_err());
    ExpenseReceiptService::upload(&db, &storage, &received.expense_id, "more.pdf", b"%PDF-1.4", "application/pdf").await.unwrap();
    assert_eq!(ExpenseReceiptService::list_by_expense(&db, &received.expense_id).await.unwrap().len(), 2);
    let found = einvoice::receive::of_expense(&db, &storage, &received.expense_id).await.unwrap().unwrap();
    assert_eq!(found.number, "RE-77");
    std::fs::remove_dir_all(folder).ok();
}
