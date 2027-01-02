//! Services bought abroad: acquisition tax and foreign-currency expenses.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::services::exchange_rate_service::ExchangeRateService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::report_service::ReportService;
use konto_core::services::settings_service::SettingsService;
use konto_core::services::vat_xml_service::{VatDeclarationInput, VatXmlService};
use konto_db::entities::{account, company_setting, currency, expense, journal_line};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, 1, d).unwrap()
}

fn chf(centimes: i64) -> Decimal {
    Decimal::new(centimes, 2)
}

async fn setup(vat_method: &str) -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let mut s: company_setting::ActiveModel =
        SettingsService::get_or_create(&db).await.unwrap().into();
    s.legal_name = Set("Muster GmbH".into());
    s.vat_number = Set(Some("CHE-123.456.789 MWST".into()));
    s.vat_method = Set(vat_method.into());
    s.flat_rate_percentage = Set(Some(Decimal::new(62, 1)));
    s.update(&db).await.unwrap();

    // 1 USD = 0.80 CHF
    let (usd, base) = (currency_id(&db, "USD").await, currency_id(&db, "CHF").await);
    ExchangeRateService::create(&db, &usd, &base, Decimal::new(80, 2), day(5), None).await.unwrap();
    db
}

async fn currency_id(db: &DatabaseConnection, code: &str) -> String {
    let q = currency::Entity::find().filter(currency::Column::Code.eq(code));
    q.one(db).await.unwrap().unwrap().id
}

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let q = account::Entity::find().filter(account::Column::Number.eq(number));
    q.one(db).await.unwrap().unwrap_or_else(|| panic!("account {number}")).id
}

/// Debit minus credit over all entries.
async fn balance(db: &DatabaseConnection, account_id: &str) -> Decimal {
    let q = journal_line::Entity::find().filter(journal_line::Column::AccountId.eq(account_id));
    q.all(db).await.unwrap().iter().map(|l| l.debit_amount - l.credit_amount).sum()
}

async fn approved(db: &DatabaseConnection, currency: &str, amount: i64, vat: &str) -> expense::Model {
    let currency = currency_id(db, currency).await;
    let exp = ExpenseService::create(
        db, None, None, "Cloud hosting", chf(amount), &currency, Some(vat.into()), day(10), None,
        None, None,
    )
    .await
    .unwrap();
    ExpenseService::approve(db, &exp.id, None, "user").await.unwrap()
}

fn declaration() -> VatDeclarationInput {
    VatDeclarationInput {
        from_date: day(1),
        to_date: day(31),
        type_of_submission: 1,
        form_of_reporting: 1,
        business_reference_id: None,
        total_consideration: Decimal::ZERO,
        supplies_to_foreign: Decimal::ZERO,
        supplies_abroad: Decimal::ZERO,
        transfer_notification: Decimal::ZERO,
        supplies_exempt: Decimal::ZERO,
        reduction_of_consideration: Decimal::ZERO,
        various_deduction: Decimal::ZERO,
        subsidies: Decimal::ZERO,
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
async fn effective_method_owes_and_deducts_the_tax() {
    let db = setup("effective").await;
    let exp = approved(&db, "USD", 100_000, "vat-bz81").await;
    assert_eq!(exp.total, chf(100_000)); // the supplier is paid without VAT

    // USD 1000 = CHF 800, tax 64.80
    assert_eq!(balance(&db, &account_id(&db, 4400).await).await, chf(80_000));
    assert_eq!(balance(&db, &account_id(&db, 1170).await).await, chf(6_480));
    assert_eq!(balance(&db, &account_id(&db, 2200).await).await, chf(-6_480));
    assert_eq!(balance(&db, &account_id(&db, 2000).await).await, chf(-80_000));

    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!(r.acquisition_tax, chf(6_480));
    assert_eq!(r.input_vat_material, chf(6_480));
    assert_eq!(r.net_vat_owed, Decimal::ZERO);
    assert!(r.output_entries.is_empty());

    let xml = VatXmlService::generate(&db, declaration()).await.unwrap();
    let text = String::from_utf8(xml.clone()).unwrap();
    assert!(text.contains("<acquisitionTax>"));
    assert!(text.contains("<turnover>800.00</turnover>"));
    check_schema(&xml, "acquisition-effective");
}

#[tokio::test]
async fn net_tax_rate_method_cannot_deduct_the_tax() {
    let db = setup("flat_rate").await;
    approved(&db, "CHF", 100_000, "vat-bz81").await;

    assert_eq!(balance(&db, &account_id(&db, 4400).await).await, chf(108_100));
    assert_eq!(balance(&db, &account_id(&db, 1170).await).await, Decimal::ZERO);
    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!(r.net_vat_owed, chf(8_100));
    let xml = VatXmlService::generate(&db, declaration()).await.unwrap();
    assert!(String::from_utf8(xml.clone()).unwrap().contains("<payableTax>81.00</payableTax>"));
    check_schema(&xml, "acquisition-net");
}

#[tokio::test]
async fn cancelling_takes_the_tax_back() {
    let db = setup("effective").await;
    let exp = approved(&db, "CHF", 10_000, "vat-bz81").await;
    ExpenseService::cancel(&db, &exp.id, "user").await.unwrap();
    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!(r.acquisition_tax, Decimal::ZERO);
}

#[tokio::test]
async fn paying_a_foreign_bill_from_a_franc_account_books_the_difference() {
    for (paid, loss) in [(82_000, 2_000), (79_000, -1_000)] {
        let db = setup("effective").await;
        let exp = approved(&db, "USD", 100_000, "vat-bz81").await;
        let cash = account_id(&db, 1000).await;

        // The amount that left the account is needed.
        assert!(ExpenseService::pay(&db, &exp.id, &cash, day(20), None, "u").await.is_err());
        let exp =
            ExpenseService::pay(&db, &exp.id, &cash, day(20), Some(chf(paid)), "u").await.unwrap();

        assert_eq!(balance(&db, &account_id(&db, 2000).await).await, Decimal::ZERO);
        assert_eq!(balance(&db, &cash).await, chf(-paid));
        let entry = exp.payment_journal_entry_id.unwrap();
        let (entry, lines) =
            konto_core::services::journal_service::JournalService::get_by_id(&db, &entry)
                .await
                .unwrap();
        assert_eq!(entry.date, day(20));
        let payables = account_id(&db, 2000).await;
        let fx: Decimal = lines
            .iter()
            .filter(|l| l.account_id != payables && l.account_id != cash)
            .map(|l| l.debit_amount - l.credit_amount)
            .sum();
        assert_eq!(fx, chf(loss));
    }
}

#[tokio::test]
async fn a_domestic_bill_is_booked_as_before() {
    let db = setup("effective").await;
    let exp = approved(&db, "CHF", 12_345, "vat-vm81").await;
    assert_eq!(exp.vat_amount, chf(1_000)); // 9.99945 rounded
    let cash = account_id(&db, 1000).await;
    ExpenseService::pay(&db, &exp.id, &cash, day(12), None, "u").await.unwrap();
    assert_eq!(balance(&db, &cash).await, chf(-13_345));
    let r = ReportService::vat_report(&db, day(1), day(31)).await.unwrap();
    assert_eq!((r.acquisition_tax, r.total_input_vat), (Decimal::ZERO, chf(1_000)));
}
