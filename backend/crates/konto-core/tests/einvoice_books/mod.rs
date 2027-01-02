//! Made-up books and e-invoices for the tests about receiving them.
#![allow(dead_code)]

use konto_core::auth::jwt::JwtService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_core::services::storage::local::LocalStorage;
use konto_migration::Migrator;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

pub const UBL: &str = include_str!("../einvoices/ubl.xml");
pub const CII: &str = include_str!("../einvoices/cii.xml");

pub async fn books() -> DatabaseConnection {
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

pub async fn rows(db: &DatabaseConnection, sql: &str) -> Vec<String> {
    let statement = Statement::from_string(db.get_database_backend(), sql.to_string());
    let found = db.query_all(statement).await.unwrap();
    found.iter().map(|r| r.try_get_by_index::<String>(0).unwrap()).collect()
}

/// The XML as a ZUGFeRD file carries it: attached inside a PDF.
pub fn pdf_with(xml: &str) -> Vec<u8> {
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

/// A folder for receipts, removed when the test is done with it.
pub struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

pub fn storage(name: &str) -> (LocalStorage, Folder) {
    let folder = std::env::temp_dir().join(format!("konto-einvoice-{name}-{}", std::process::id()));
    (LocalStorage::new(folder.clone()), Folder(folder))
}
