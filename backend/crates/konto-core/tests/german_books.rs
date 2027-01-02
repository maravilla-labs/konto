//! Books of a made-up German company, in euros and with either German chart.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::import::accounts_import::execute_accounts_import;
use konto_core::import::opening_import::execute_opening_import;
use konto_core::services::ustva_service;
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
use konto_core::services::settings_service::SettingsService;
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

#[tokio::test]
async fn the_setup_installs_the_chart_and_the_currency() {
    for (chart, receivables) in [("de-03", 1400), ("de-04", 1200)] {
        let db = books(chart).await;
        let settings = SettingsService::get_or_create(&db).await.unwrap();
        assert_eq!((settings.chart.as_str(), settings.number_format.as_str()), (chart, "de"));
        assert_eq!(settings.default_currency_id.as_deref(), Some("cur-eur"));
        assert_eq!(ExchangeRateService::base_currency(&db).await.unwrap().code, "EUR");
        assert_eq!(AccountRole::Receivables.account(&db).await.unwrap().number, receivables);

        // Swiss roles stay empty, although their Swiss numbers exist here too.
        use AccountRole::*;
        for role in AccountRole::ALL {
            let swiss = matches!(role, Bank | VatDifference | Wages | CostAhv | CostFak | CostBvg
                | CostUvg | CostKtg | OwedAhv | OwedFak | OwedBvg | OwedUvg | OwedKtg | OwedWithholdingTax);
            assert_eq!(role.find(&db).await.unwrap().is_none(), swiss, "{chart} {role:?}");
        }
        let open = expense_category::Entity::find().filter(expense_category::Column::AccountId.is_null());
        assert_eq!(open.count(&db).await.unwrap(), 0);
        let active = vat_rate::Entity::find().filter(vat_rate::Column::IsActive.eq(true));
        let active = active.all(&db).await.unwrap();
        assert_eq!(active.len(), 15);
        // Every German rate names its accounts; the Swiss ones are switched off.
        assert!(active.iter().all(|r| r.id.starts_with("vat-de") || r.id == "vat-rc0" || r.id == "vat-ex0"));
        assert!(active.iter().all(|r| r.revenue_account_id.is_some() || r.input_account_id.is_some()));
        let texts = dunning_level::Entity::find().all(&db).await.unwrap();
        assert!(texts.iter().all(|l| !l.body_template.contains("CHF")));
        assert!(texts.iter().any(|l| l.body_template.contains("EUR 10.00")));
    }
}

#[tokio::test]
async fn a_year_of_bookings() {
    for (chart, [bank, receivable, payable, revenue, cost, gain, retained]) in [
        ("de-03", [1200, 1400, 1600, 8400, 4900, 2660, 860]),
        ("de-04", [1800, 1200, 3300, 4400, 6300, 4840, 2970]),
    ] {
        let db = books(chart).await;
        let number = |n: i32| account::Entity::find().filter(account::Column::Number.eq(n)).one(&db);
        let bank_id = number(bank).await.unwrap().unwrap().id;
        db.execute_unprepared(&format!(
            "INSERT INTO bank_accounts (id, name, bank_name, iban, currency_id, account_id, is_default, \
             created_at, updated_at) VALUES ('bank', 'Bank', 'Musterbank', 'DE89370400440532013000', \
             'cur-eur', '{bank_id}', 1, '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
        ))
        .await
        .unwrap();

        let opening = format!(
            "Datum;Konto;Bezeichnung;Soll;Haben\n2027-01-01;{bank};Bank;25000;\n\
             2027-01-01;{};Stammkapital;;25000\n",
            if chart == "de-03" { "0800" } else { "2900" }
        );
        assert_eq!(execute_opening_import(&db, opening.as_bytes()).await.unwrap().errors, 0);

        let line = LineInput {
            description: "Beratung".into(),
            quantity: Decimal::ONE,
            unit_price: Decimal::from(1000),
            vat_rate_id: Some("vat-de19".into()),
            account_id: None,
            discount_percent: None,
        };
        let invoice = InvoiceService::create(
            &db, "customer", None, day(1, 10), day(1, 20), None, Some("cur-eur".into()), None, None, vec![line], None,
            None, None, None, None,
        )
        .await
        .unwrap();
        german_invoice::set_service_period(&db, &invoice.id, Some(day(1, 10)), None).await.unwrap();
        InvoiceService::send_invoice(&db, &invoice.id, USER).await.unwrap();
        assert_eq!(balance(&db, receivable).await, Decimal::from(1190));
        InvoiceService::mark_paid(&db, &invoice.id, day(2, 1), "bank", None, USER).await.unwrap();

        // 500 dollars at 0.90 are 450 euros; 440 leave the account.
        let rate = Decimal::new(90, 2);
        ExchangeRateService::create(&db, "cur-usd", "cur-eur", rate, day(3, 1), None).await.unwrap();
        let expense = ExpenseService::create(
            &db, None, None, "Server", Decimal::from(500), "cur-usd", None, day(3, 1), None, None, None,
        )
        .await
        .unwrap();
        ExpenseService::approve(&db, &expense.id, None, USER).await.unwrap();
        assert_eq!(balance(&db, cost).await, Decimal::from(450));
        // The advance return says when it counts converted amounts.
        let foreign = |month| ustva_service::vat_return(&db, 2027, Some(month), None);
        assert!(!foreign(1).await.unwrap().foreign_currency);
        assert!(foreign(3).await.unwrap().foreign_currency);
        ExpenseService::pay(&db, &expense.id, &bank_id, day(3, 5), Some(Decimal::from(440)), USER)
            .await
            .unwrap();
        for (account, amount) in [
            (bank, 25750), (receivable, 0), (payable, 0), (revenue, -1000), (gain, -10),
        ] {
            assert_eq!(balance(&db, account).await, Decimal::from(amount), "{chart} {account}");
        }

        let flow = CashFlowService::cash_flow_report(&db, day(1, 1), day(12, 31)).await.unwrap();
        assert_eq!(flow.closing_balance, Decimal::from(25750));
        let overview = DashboardChartsService::overview(&db, 2027).await.unwrap();
        assert_eq!((overview.total_income, overview.total_expenses), (Decimal::from(1010), Decimal::from(450)));

        let result = Decimal::from(560);
        let profit = ReportService::profit_loss(&db, day(1, 1), day(12, 31)).await.unwrap();
        assert_eq!(profit.net_income, result);
        let sheet = ReportService::balance_sheet(&db, day(12, 31)).await.unwrap();
        assert_eq!(sheet.total_assets, sheet.total_liabilities_equity);

        let year = FiscalYearService::list(&db, 1, 10, None).await.unwrap().0.remove(0);
        FiscalYearService::close(&db, &year.id, USER).await.unwrap();
        assert_eq!(balance(&db, retained).await, -result);
        let sheet = ReportService::balance_sheet(&db, day(12, 31)).await.unwrap();
        assert_eq!(sheet.total_assets, sheet.total_liabilities_equity);
    }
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
async fn each_vat_rate_books_to_its_accounts() {
    // Receivables, revenue 19, 7 and EU, VAT owed 19, 7 and § 13b, input VAT 19
    // and § 13b, general costs and payables.
    let de03 = [1400, 8400, 8300, 8336, 1776, 1771, 1787, 1576, 1577, 4900, 1600];
    let de04 = [1200, 4400, 4300, 4336, 3806, 3801, 3837, 1406, 1407, 6300, 3300];
    for (chart, numbers) in [("de-03", de03), ("de-04", de04)] {
        let db = books(chart).await;
        db.execute_unprepared(
            "INSERT INTO contacts (id, contact_type, name1, address, postal_code, city, country, vat_number, language, vat_mode, \
             is_active, created_at, updated_at) VALUES ('eu', 'company', 'Client SARL', 'Rue 3', '75000', 'Ville', 'FR', \
             'FR00000000000', 'fr', 'auto', 1, '2027-01-01 00:00:00', '2027-01-01 00:00:00')",
        )
        .await
        .unwrap();
        for (contact, mode, rate) in [("customer", "normal", "vat-de19"), ("eu", "reverse_charge", "vat-rc0")] {
            let found = ContactService::get_by_id(&db, contact).await.unwrap();
            let resolved = VatResolutionService::resolve_vat_mode(&found, ChartKind::of(&db).await.unwrap());
            assert_eq!(resolved, mode);
            let default = VatResolutionService::default_vat_rate_for_mode(&db, &resolved).await.unwrap();
            assert_eq!(default.as_deref(), Some(rate));
        }

        invoice(&db, "customer", vec![line(1000, "vat-de19"), line(200, "vat-de7")]).await;
        invoice(&db, "eu", vec![line(500, "vat-rc0")]).await;
        expense(&db, 100, "vat-de-v19").await;
        expense(&db, 200, "vat-de-b19").await;
        let wanted = [1904, -1000, -200, -500, -190, -14, -38, 19, 38, 300, -319];
        for (number, amount) in numbers.iter().zip(wanted) {
            assert_eq!(balance(&db, *number).await, Decimal::from(amount), "{chart} {number}");
        }

        // A credit note takes the 7 % revenue and its VAT back.
        let note = CreditNoteService::create(
            &db, "customer", None, day(4, 1), Some("cur-eur".into()), None,
            vec![CreditLine {
                description: "Gutschrift".into(),
                quantity: Decimal::ONE,
                unit_price: Decimal::from(200),
                vat_rate_id: Some("vat-de7".into()),
                account_id: account_id(&db, numbers[1]).await,
            }],
            None,
        )
        .await
        .unwrap();
        CreditNoteService::issue(&db, &note.id, USER).await.unwrap();
        for (number, amount) in [(numbers[0], 1690), (numbers[2], 0), (numbers[5], 0)] {
            assert_eq!(balance(&db, number).await, Decimal::from(amount), "{chart} {number}");
        }
    }
}

#[tokio::test]
async fn currency_and_chart_are_fixed_after_the_first_entry() {
    let db = books("de-04").await;
    CurrencyService::set_ledger_currency(&db, "cur-chf").await.unwrap();
    CurrencyService::set_ledger_currency(&db, "cur-eur").await.unwrap();
    // Nothing is booked yet, so the numbers can still be changed.
    SetupService::configure_company(&db, company("de-03"), "de").await.unwrap();
    assert!(SetupService::configure_company(&db, company("ch-kmu"), "de").await.is_err());

    let opening = "Datum;Konto;Soll;Haben\n2027-01-01;1000;5;\n2027-01-01;0800;;5\n";
    execute_opening_import(&db, opening.as_bytes()).await.unwrap();
    let error = CurrencyService::set_ledger_currency(&db, "cur-chf").await.unwrap_err();
    assert!(error.to_string().contains("journal entries"), "{error}");
    assert!(CurrencyService::update(&db, "cur-eur", "CHF", "Euro", "E", None).await.is_err());
    assert!(SetupService::configure_company(&db, company("de-04"), "de").await.is_err());
    // The same answers again change nothing.
    SetupService::configure_company(&db, company("de-03"), "de").await.unwrap();
}

#[tokio::test]
async fn the_net_tax_rate_method_and_unknown_charts_are_refused() {
    let db = empty().await;
    let flat = CompanyInput {
        vat_method: Some("flat_rate".into()),
        flat_rate_percentage: Some(5.0),
        ..company("de-04")
    };
    assert!(set_up(&db, flat).await.unwrap_err().contains("Swiss"));
    assert!(set_up(&db, company("fr-1")).await.unwrap_err().contains("fr-1"));
    set_up(&db, company("de-04")).await.unwrap();
}

#[tokio::test]
async fn a_list_of_ones_own_accounts() {
    let db = books("de-03").await;
    let list = "Konto;Bezeichnung;Typ\n0490;Anlagen;\n8401;Umsatz Nord;\n4999;Erstattungen;revenue\n\
                4998;Falsch;Sonstiges\n1400;Schon da;\n";
    let out = execute_accounts_import(&db, list.as_bytes()).await.unwrap();
    assert_eq!((out.imported, out.errors), (3, 1));
    for (number, account_type, class) in
        [(490, "asset", "fixed_asset"), (8401, "revenue", "revenue"), (4999, "revenue", "revenue")]
    {
        let found = account::Entity::find().filter(account::Column::Number.eq(number)).one(&db).await;
        let found = found.unwrap().unwrap();
        assert_eq!((found.account_type.as_str(), found.account_class.as_str()), (account_type, class));
        assert_eq!(found.parent_id, None);
    }
}
