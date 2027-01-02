//! The figures of the German advance VAT return: which field each booking goes
//! to, with VAT due when invoiced and due when paid.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code, unused_imports)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::import::accounts_import::execute_accounts_import;
use konto_core::import::opening_import::execute_opening_import;
use konto_core::services::account_role::AccountRole;
use konto_core::services::cash_flow_service::CashFlowService;
use konto_core::services::chart_service::ChartKind;
use konto_core::services::contact_service::ContactService;
use konto_core::services::credit_note_service::{CreditNoteService, LineInput as CreditLine};
use konto_core::services::vat_resolution_service::VatResolutionService;
use konto_core::services::currency_service::CurrencyService;
use konto_core::services::dashboard_charts_service::DashboardChartsService;
use konto_core::services::exchange_rate_service::ExchangeRateService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::german_invoice;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::{InvoiceService, LineInput};
use konto_core::services::report_service::ReportService;
use konto_core::services::settings_service::{GermanCompany, SettingsService};
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_db::entities::{account, dunning_level, expense_category, vat_rate};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const USER: &str = "user";

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

fn company(chart: &str) -> CompanyInput {
    CompanyInput {
        legal_name: "Muster UG (haftungsbeschränkt)".into(),
        country: Some("DE".into()),
        default_currency: Some("cur-eur".into()),
        chart: Some(chart.into()),
        street: Some("Beispielweg 1".into()),
        postal_code: Some("10000".into()),
        city: Some("Musterstadt".into()),
        ..Default::default()
    }
}

async fn empty() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db
}

async fn set_up(db: &DatabaseConnection, company: CompanyInput) -> Result<(), String> {
    let input = SetupInput {
        admin_email: "admin@example.com".into(),
        admin_password: "Test-Pass-123".into(),
        admin_full_name: "Erika Muster".into(),
        admin_language: "de".into(),
        company,
    };
    let jwt = JwtService::new("test", 60, 60);
    SetupService::complete_setup(db, &jwt, input).await.map(|_| ()).map_err(|e| e.to_string())
}

async fn books(chart: &str) -> DatabaseConnection {
    let db = empty().await;
    set_up(&db, company(chart)).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    db.execute_unprepared("UPDATE company_settings SET register_court = 'Amtsgericht Musterstadt', register_number = 'HRB 1', managing_directors = 'Erika Muster'").await.unwrap();
    db.execute_unprepared("UPDATE company_settings SET vat_number = 'DE000000000'").await.unwrap();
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

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let found = account::Entity::find().filter(account::Column::Number.eq(number)).one(db).await;
    found.unwrap().unwrap().id
}

async fn balance(db: &DatabaseConnection, number: i32) -> Decimal {
    let rows = ReportService::trial_balance(db, Some(day(12, 31))).await.unwrap();
    rows.iter().find(|r| r.account_number == number).map_or(Decimal::ZERO, |r| r.balance)
}

use konto_core::services::ustva_service::{self, VatReturn};

const VAT_ID: &str = "UPDATE contacts SET vat_number = 'FR00000000000' WHERE id = 'customer'";

fn field(report: &VatReturn, field: u8) -> Decimal {
    report.figures.iter().find(|f| f.field == field).map_or(Decimal::ZERO, |f| f.amount)
}

fn fields(report: &VatReturn) -> Vec<(u8, Decimal)> {
    report.figures.iter().map(|f| (f.field, f.amount)).collect()
}

async fn month(db: &DatabaseConnection, month: u32) -> VatReturn {
    ustva_service::vat_return(db, 2027, Some(month), None).await.unwrap()
}

fn money(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn line(net: i64, vat_rate_id: &str) -> LineInput {
    LineInput {
        description: "Leistung".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(net),
        vat_rate_id: Some(vat_rate_id.into()),
        account_id: None,
        discount_percent: None,
    }
}

async fn invoice(db: &DatabaseConnection, contact: &str, lines: Vec<LineInput>) -> String {
    let invoice = InvoiceService::create(
        db, contact, None, day(1, 10), day(1, 20), None, Some("cur-eur".into()), None, None, lines,
        None, None, None, None, None,
    )
    .await
    .unwrap();
    german_invoice::set_service_period(db, &invoice.id, Some(day(1, 10)), None).await.unwrap();
    InvoiceService::send_invoice(db, &invoice.id, USER).await.unwrap();
    invoice.id
}

async fn expense(db: &DatabaseConnection, net: i64, vat_rate_id: &str) {
    let expense = ExpenseService::create(
        db, None, None, "Einkauf", Decimal::from(net), "cur-eur", Some(vat_rate_id.into()),
        day(3, 1), None, None, None,
    )
    .await
    .unwrap();
    ExpenseService::approve(db, &expense.id, None, USER).await.unwrap();
}

#[tokio::test]
async fn each_booking_goes_to_its_field() {
    for chart in ["de-03", "de-04"] {
        let db = books(chart).await;
        db.execute_unprepared(VAT_ID).await.unwrap();
        invoice(&db, "customer", vec![line(1000, "vat-de19"), line(200, "vat-de7")]).await;
        invoice(&db, "customer", vec![line(10, "vat-de19"), line(500, "vat-rc0")]).await;
        invoice(&db, "customer", vec![line(300, "vat-ex0"), line(70, "vat-de-drittland")]).await;
        expense(&db, 100, "vat-de-v19").await;
        expense(&db, 200, "vat-de-b19").await;
        expense(&db, 50, "vat-de-eub19").await;
        expense(&db, 40, "vat-de-eu19").await;

        // Invoices are dated January, expenses March.
        let january = ustva_service::vat_return(&db, 2027, None, Some(1)).await.unwrap();
        let wanted = [
            (21, "500"), (43, "300"), (45, "70"), (46, "50"), (47, "9.50"), (61, "7.60"), (66, "19"),
            (67, "47.50"), (81, "1010"), (84, "200"), (85, "38"), (86, "200"), (89, "40"),
        ];
        let wanted: Vec<_> = wanted.iter().map(|(f, a)| (*f, money(a))).collect();
        assert_eq!(fields(&january), wanted, "{chart}");
        // 191.90 + 14 + 7.60 on bases, 9.50 + 38 entered, less 19 + 7.60 + 47.50.
        assert_eq!(january.to_pay, money("186.90"), "{chart}");
        assert_eq!(january.figures.iter().find(|f| f.field == 81).unwrap().bookings.len(), 2);
        assert!(january.without_code.is_empty());
    }
}

#[tokio::test]
async fn vat_due_when_paid_follows_the_money() {
    let db = books("de-04").await;
    db.execute_unprepared("UPDATE company_settings SET vat_on_payment = 1").await.unwrap();
    db.execute_unprepared(VAT_ID).await.unwrap();
    let id = invoice(&db, "customer", vec![line(1000, "vat-de19"), line(500, "vat-rc0")]).await;
    let january = month(&db, 1).await;
    assert_eq!((field(&january, 81), field(&january, 21)), (Decimal::ZERO, money("500")));

    let bank = account_id(&db, 1800).await;
    db.execute_unprepared(&format!(
        "INSERT INTO bank_accounts (id, name, bank_name, iban, account_id, currency_id, is_default, created_at, updated_at) VALUES \
         ('bank', 'Bank', 'Bank', 'DE89370400440532013000', '{bank}', 'cur-eur', 1, '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
    ))
    .await
    .unwrap();
    // 1,690 in total; half of it arrives in May, the rest in June.
    for (month_of, amount) in [(5, 845), (6, 845)] {
        InvoiceService::record_payment(&db, &id, Decimal::from(amount), day(month_of, 3), "bank", None, None, None, USER)
            .await
            .unwrap();
    }
    let may = month(&db, 5).await;
    assert_eq!(fields(&may), vec![(81, money("500"))]);
    assert_eq!(may.to_pay, money("95.00"));
    assert_eq!(field(&month(&db, 6).await, 81), money("500"));

    // A credit note on an unpaid invoice was never received, so it lowers nothing.
    let open = invoice(&db, "customer", vec![line(100, "vat-de19")]).await;
    let note = CreditNoteService::create(
        &db, "customer", Some(open), day(7, 1), Some("cur-eur".into()), None,
        vec![CreditLine {
            description: "Gutschrift".into(),
            quantity: Decimal::ONE,
            unit_price: Decimal::from(100),
            vat_rate_id: Some("vat-de19".into()),
            account_id: account_id(&db, 4400).await,
        }],
        None,
    )
    .await
    .unwrap();
    CreditNoteService::issue(&db, &note.id, USER).await.unwrap();
    assert!(month(&db, 7).await.figures.is_empty());
}

#[tokio::test]
async fn only_known_forms_and_whole_periods() {
    let db = books("de-04").await;
    assert!(ustva_service::vat_return(&db, 2028, Some(1), None).await.is_err());
    assert!(ustva_service::vat_return(&db, 2027, None, None).await.is_err());
    assert!(ustva_service::vat_return(&db, 2027, Some(1), Some(1)).await.is_err());
}

/// An invoice written in February for work done in January belongs to January.
#[tokio::test]
async fn sales_count_when_they_were_performed() {
    let db = books("de-04").await;
    db.execute_unprepared(VAT_ID).await.unwrap();
    let lines = vec![line(1000, "vat-de19"), line(300, "vat-ex0"), line(400, "vat-de-eul")];
    let id = InvoiceService::create(
        &db, "customer", None, day(3, 5), day(3, 20), None, Some("cur-eur".into()), None, None, lines,
        None, None, None, None, None,
    )
    .await
    .unwrap()
    .id;
    german_invoice::set_service_period(&db, &id, Some(day(1, 10)), None).await.unwrap();
    InvoiceService::send_invoice(&db, &id, USER).await.unwrap();
    assert_eq!(fields(&month(&db, 1).await), vec![(43, money("300")), (81, money("1000"))]);
    // Goods into the EU count with the invoice, at the latest the month after.
    assert_eq!(fields(&month(&db, 2).await), vec![(41, money("400"))]);
    assert!(month(&db, 3).await.figures.is_empty());
}

#[tokio::test]
async fn the_method_changes_only_without_open_invoices() {
    let db = books("de-04").await;
    db.execute_unprepared(VAT_ID).await.unwrap();
    invoice(&db, "customer", vec![line(100, "vat-de19")]).await;
    let switch = || {
        let german = GermanCompany { vat_on_payment: Some(true), ..Default::default() };
        SettingsService::update(
            &db, "Muster", None, "Beispielweg 1", "10000", "Musterstadt", "DE", None, None, None, None, "effective",
            None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None,
            None, None, None, None, None, None, None, None, german,
        )
    };
    let refused = switch().await.unwrap_err().to_string();
    assert!(refused.contains("RE-"), "{refused}");
    db.execute_unprepared("UPDATE invoices SET status = 'paid'").await.unwrap();
    assert!(switch().await.unwrap().vat_on_payment);
}
