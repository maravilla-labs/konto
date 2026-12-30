//! VAT, reversal and bank import tests against a fully migrated database.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::services::bank_import_service::BankImportService;
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::report_service::ReportService;
use konto_core::services::settings_service::SettingsService;
use konto_core::services::vat_xml_service::{VatDeclarationInput, VatXmlService};
use konto_db::entities::{account, company_setting};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, 1, d).unwrap()
}

async fn setup(vat_method: &str) -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let mut s: company_setting::ActiveModel =
        SettingsService::get_or_create(&db).await.unwrap().into();
    s.legal_name = Set("Muster & Söhne GmbH".into());
    s.vat_number = Set(Some("CHE-123.456.789 MWST".into()));
    s.vat_method = Set(vat_method.into());
    s.flat_rate_percentage = Set(Some(Decimal::new(62, 1)));
    s.update(&db).await.unwrap();
    db
}

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let q = account::Entity::find().filter(account::Column::Number.eq(number));
    q.one(db).await.unwrap().unwrap_or_else(|| panic!("account {number}")).id
}

/// Post `debit` to `credit`, tagging the side that carries the VAT code.
async fn book(db: &DatabaseConnection, debit: i32, credit: i32, amount: i64, vat: &str, tag_debit: bool) -> String {
    let amount = Decimal::from(amount);
    let vat = Some(vat.to_string());
    let line = |account_id, d, c, vat_rate_id| JournalLineInput {
        account_id,
        debit_amount: d,
        credit_amount: c,
        description: None,
        vat_rate_id,
    };
    let lines = vec![
        line(account_id(db, debit).await, amount, Decimal::ZERO, vat.clone().filter(|_| tag_debit)),
        line(account_id(db, credit).await, Decimal::ZERO, amount, vat.filter(|_| !tag_debit)),
    ];
    let (entry, _) =
        JournalService::create(db, day(10), "test", None, None, None, None, lines).await.unwrap();
    JournalService::post_entry(db, &entry.id).await.unwrap();
    entry.id
}

fn declaration(total: i64, foreign: i64) -> VatDeclarationInput {
    VatDeclarationInput {
        from_date: day(1),
        to_date: day(31),
        type_of_submission: 1,
        form_of_reporting: 1,
        business_reference_id: None,
        total_consideration: Decimal::new(total, 2),
        supplies_to_foreign: Decimal::new(foreign, 2),
        supplies_abroad: Decimal::ZERO,
        transfer_notification: Decimal::ZERO,
        supplies_exempt: Decimal::ZERO,
        reduction_of_consideration: Decimal::ZERO,
        various_deduction: Decimal::ZERO,
        subsidies: Decimal::ONE,
        donations: Decimal::ZERO,
    }
}

/// Validates against the official schema when `KONTO_ECH0217_XSD` points at it.
fn check_schema(xml: &[u8], name: &str) {
    let Some(xsd) = std::env::var_os("KONTO_ECH0217_XSD") else { return };
    let file = std::env::temp_dir().join(format!("konto-{}-{name}.xml", std::process::id()));
    std::fs::write(&file, xml).unwrap();
    let out = std::process::Command::new("xmllint")
        .args(["--nonet", "--noout", "--schema"])
        .arg(xsd)
        .arg(&file)
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[tokio::test]
async fn effective_vat_nets_credit_notes_and_splits_input_tax() {
    let db = setup("effective").await;
    book(&db, 1100, 3200, 1000, "vat-81", false).await;
    book(&db, 3200, 1100, 200, "vat-81", true).await; // credit note
    book(&db, 1100, 3200, 500, "vat-ex0", false).await; // export
    book(&db, 4400, 2000, 100, "vat-vm81", true).await; // material
    book(&db, 1521, 2000, 300, "vat-vm81", true).await; // investment
    book(&db, 1521, 2000, 100, "vat-81", true).await; // purchase with a sales code

    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!(r.total_output_taxable, Decimal::from(1300));
    assert_eq!(r.total_output_vat, Decimal::new(6480, 2));
    assert_eq!(r.input_vat_material, Decimal::new(810, 2));
    assert_eq!(r.input_vat_investments, Decimal::new(3240, 2));
    assert_eq!(r.net_vat_owed, Decimal::new(2430, 2));

    let xml = VatXmlService::generate(&db, declaration(130_000, 50_000)).await.unwrap();
    let text = String::from_utf8(xml.clone()).unwrap();
    assert!(text.contains("<uid>CHE123456789</uid>"));
    assert!(text.contains("<payableTax>24.30</payableTax>"));
    check_schema(&xml, "effective");

    // Deductions that do not match the ledger are refused.
    assert!(VatXmlService::generate(&db, declaration(130_000, 0)).await.is_err());
}

#[tokio::test]
async fn net_tax_rate_leaves_exports_out_of_the_base() {
    let db = setup("flat_rate").await;
    book(&db, 1100, 3200, 1000, "vat-81", false).await;
    book(&db, 1100, 3200, 500, "vat-ex0", false).await;

    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!(r.net_vat_owed, Decimal::new(6702, 2)); // 6.2% of 1081.00
    let xml = VatXmlService::generate(&db, declaration(158_100, 50_000)).await.unwrap();
    check_schema(&xml, "net");
}

#[tokio::test]
async fn a_reversed_entry_disappears_once_and_only_once() {
    let db = setup("effective").await;
    book(&db, 1100, 3200, 1000, "vat-81", false).await;
    let id = book(&db, 1100, 3200, 400, "vat-81", false).await;
    let (reversal, _) = JournalService::reverse_entry(&db, &id, "user").await.unwrap();

    assert_eq!(reversal.status, "reversed");
    assert_eq!(JournalService::bulk_post(&db, None, true, None).await.unwrap(), 0);
    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!(r.total_output_taxable, Decimal::from(1000));
}

#[tokio::test]
async fn importing_a_statement_again_adds_nothing() {
    let db = setup("effective").await;
    let entry = "<Ntry><Amt Ccy=\"CHF\">12.50</Amt><CdtDbtInd>DBIT</CdtDbtInd>\
        <BookgDt><Dt>2027-01-05</Dt></BookgDt><AddtlNtryInf>Coffee</AddtlNtryInf></Ntry>";
    let stmt = |n: usize| format!("<Document><Stmt>{}</Stmt></Document>", entry.repeat(n));
    // The import only needs the id; the account's own details do not matter.
    db.execute_unprepared("PRAGMA foreign_keys = OFF").await.unwrap();
    let bank = "bank-1".to_string();

    // Two equal payments in one file are both real.
    let two = BankImportService::parse_camt053(&stmt(2)).unwrap();
    let first = BankImportService::import(&db, &bank, &two).await.unwrap();
    assert_eq!((first.imported, first.skipped), (2, 0));
    let again = BankImportService::import(&db, &bank, &two).await.unwrap();
    assert_eq!((again.imported, again.skipped), (0, 2));
    // Two uploads at the same moment add the statement once.
    let other = BankImportService::parse_camt053(&stmt(2).replace("Coffee", "Tea")).unwrap();
    let (a, b) = tokio::join!(
        BankImportService::import(&db, &bank, &other),
        BankImportService::import(&db, &bank, &other)
    );
    assert_eq!(a.unwrap().imported + b.unwrap().imported, 2);
    // A longer, overlapping statement adds only the new one.
    let three = BankImportService::parse_camt053(&stmt(3)).unwrap();
    let more = BankImportService::import(&db, &bank, &three).await.unwrap();
    assert_eq!((more.imported, more.skipped), (1, 2));
}
