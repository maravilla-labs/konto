//! Invoices and credit notes: amounts, booking and the PDF.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::services::credit_note_service::{self, CreditNoteService};
use konto_core::services::exchange_rate_service::ExchangeRateService;
use konto_core::services::invoice_service::{self, InvoiceService};
use konto_core::services::pdf_credit_note::PdfCreditNoteService;
use konto_core::services::pdf_invoice::PdfInvoiceService;
use konto_core::services::report_service::ReportService;
use konto_core::services::settings_service::SettingsService;
use konto_db::entities::{account, bank_account, company_setting, currency, invoice, journal_line};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const VAT_81: &str = "vat-81";

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, 1, 10).unwrap()
}

fn dec(s: &str) -> Decimal {
    s.parse().unwrap()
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
async fn balance(db: &DatabaseConnection, number: i32) -> Decimal {
    let id = account_id(db, number).await;
    let q = journal_line::Entity::find().filter(journal_line::Column::AccountId.eq(id));
    q.all(db).await.unwrap().iter().map(|l| l.debit_amount - l.credit_amount).sum()
}

async fn setup() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let mut s: company_setting::ActiveModel =
        SettingsService::get_or_create(&db).await.unwrap().into();
    s.legal_name = Set("Muster & Söhne [Bau] GmbH".into());
    s.street = Set("Musterweg 1".into());
    s.postal_code = Set("3000".into());
    s.city = Set("Bern".into());
    s.vat_number = Set(Some("CHE-123.456.789 MWST".into()));
    s.update(&db).await.unwrap();
    let now = chrono::Utc::now().naive_utc();
    db.execute_unprepared(&format!(
        "INSERT INTO contacts (id, contact_type, name1, address, postal_code, city, country, language, \
         vat_mode, is_active, created_at, updated_at) VALUES \
         ('swiss', 'company', 'Kunde #1 \"AG\" // [x', 'Gasse 1', '8000', 'Zürich', 'Schweiz', 'de', 'auto', 1, '{now}', '{now}'), \
         ('german', 'company', 'Kunde GmbH', 'Weg 2', '10115', 'Berlin', 'DE', 'de', 'auto', 1, '{now}', '{now}')"
    ))
    .await
    .unwrap();
    bank_account::ActiveModel {
        id: Set("bank".into()),
        name: Set("Main".into()),
        bank_name: Set("Musterbank".into()),
        iban: Set("CH4889144123456789012".into()),
        is_default: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();
    // 1 EUR = 0.95 CHF
    let (eur, chf) = (currency_id(&db, "EUR").await, currency_id(&db, "CHF").await);
    ExchangeRateService::create(&db, &eur, &chf, dec("0.95"), day(), None).await.unwrap();
    db
}

async fn sent(
    db: &DatabaseConnection,
    contact: &str,
    currency: &str,
    lines: &[(&str, &str, Option<&str>)],
) -> invoice::Model {
    let account = account_id(db, 3400).await;
    let lines = lines
        .iter()
        .map(|(quantity, price, vat)| invoice_service::LineInput {
            description: "Beratung [A] // *wichtig*".into(),
            quantity: dec(quantity),
            unit_price: dec(price),
            vat_rate_id: vat.map(Into::into),
            account_id: Some(account.clone()),
            discount_percent: None,
        })
        .collect();
    let currency = currency_id(db, currency).await;
    let inv = InvoiceService::create(
        db, contact, None, day(), day(), None, Some(currency), None, None, lines, None, None, None,
        None, None,
    )
    .await
    .unwrap();
    InvoiceService::send_invoice(db, &inv.id, "user").await.unwrap()
}

/// The text of a PDF, if `pdftotext` is installed.
fn pdf_text(name: &str, pdf: &[u8]) -> Option<String> {
    assert!(pdf.starts_with(b"%PDF"));
    let path = std::env::temp_dir().join(format!("konto-{name}-{}.pdf", std::process::id()));
    std::fs::write(&path, pdf).unwrap();
    let out = std::process::Command::new("pdftotext").arg("-layout").arg(&path).arg("-").output();
    if std::env::var_os("KONTO_KEEP_PDF").is_none() {
        std::fs::remove_file(&path).unwrap();
    }
    out.ok().map(|o| String::from_utf8(o.stdout).unwrap())
}

fn assert_contains(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part} is missing in:\n{text}");
    }
}

#[tokio::test]
async fn amounts_are_centimes_and_each_vat_rate_is_shown() {
    let db = setup().await;
    let vat26 = "vat-26-red";
    db.execute_unprepared(&format!(
        "INSERT INTO vat_rates (id, code, name, rate, vat_type, vat_category, is_active) \
         VALUES ('{vat26}', 'T26', 'Reduced', 2.6, 'exclusive', 'supply', 1)"
    ))
    .await
    .unwrap();
    let inv = sent(&db, "swiss", "CHF", &[
        ("1", "99.99", Some(VAT_81)), ("3", "400", Some(vat26)),
    ])
    .await;
    // 8.10 + 31.20
    assert_eq!((inv.subtotal, inv.vat_amount, inv.total), (dec("1299.99"), dec("39.30"), dec("1339.29")));
    assert_eq!(balance(&db, 1100).await, dec("1339.29"));
    assert_eq!(balance(&db, 3400).await, dec("-1299.99"));
    assert_eq!(balance(&db, 2200).await, dec("-39.30"));

    // Reports show revenue and liabilities as positive amounts, in lines and totals.
    let pl = ReportService::profit_loss(&db, day(), day()).await.unwrap();
    assert_eq!((pl.revenue[0].balance, pl.total_revenue), (dec("1299.99"), dec("1299.99")));
    let grouped = ReportService::swiss_income_statement(&db, day(), day()).await.unwrap();
    assert_eq!(grouped.subtotals.operating_revenue, pl.total_revenue);
    assert_eq!(grouped.subtotals.net_result, pl.net_income);
    let sheet = ReportService::balance_sheet(&db, day()).await.unwrap();
    let vat = sheet.liabilities.iter().find(|r| r.account_number == 2200).unwrap();
    assert_eq!(vat.balance, dec("39.30"));
    assert_eq!(sheet.total_assets, sheet.total_liabilities_equity);

    let pdf = PdfInvoiceService::generate(&db, &inv.id).await.unwrap();
    let Some(text) = pdf_text("chf", &pdf) else { return };
    assert_contains(&text, &[
        "Kunde #1 \"AG\" // [x", "Muster & Söhne [Bau] GmbH", "Zahlbar bis", "10.01.2027",
        "Beratung [A] // wichtig", "zzgl. 8.1% MWST auf 99.99", "8.10", "zzgl. 2.6% MWST auf 1’200.00",
        "CHF 1’339.29", "Empfangsschein",
    ]);
    // Swiss by VAT rules although the contact says "Schweiz", and not named at home.
    for absent in ["Schweiz", "Ausfuhr", "Kontaktperson"] {
        assert!(!text.contains(absent), "{absent} in:\n{text}");
    }
}

#[tokio::test]
async fn euro_documents_say_euro_and_cancel_out_at_the_same_rate() {
    let db = setup().await;
    let inv = sent(&db, "german", "EUR", &[("2", "500", None)]).await;
    assert_eq!(balance(&db, 1100).await, dec("950"));

    let (eur, chf) = (currency_id(&db, "EUR").await, currency_id(&db, "CHF").await);
    ExchangeRateService::create(&db, &eur, &chf, dec("0.90"), day().succ_opt().unwrap(), None).await.unwrap();
    let line = credit_note_service::LineInput {
        description: "Rückerstattung".into(),
        quantity: dec("2"),
        unit_price: dec("500"),
        vat_rate_id: None,
        account_id: account_id(&db, 3400).await,
    };
    let note = CreditNoteService::create(
        &db, "german", Some(inv.id.clone()), day().succ_opt().unwrap(), Some(eur), None, vec![line], None,
    )
    .await
    .unwrap();
    CreditNoteService::issue(&db, &note.id, "user").await.unwrap();
    assert_eq!(balance(&db, 1100).await, dec("0"));
    assert_eq!(balance(&db, 3400).await, dec("0"));

    let pdf = PdfInvoiceService::generate(&db, &inv.id).await.unwrap();
    let Some(text) = pdf_text("eur", &pdf) else { return };
    assert_contains(&text, &["Deutschland", "EUR 1’000.00", "Reverse Charge", "DE-10115 Berlin", "1 000.00"]);
    assert!(!text.contains("CHF"), "{text}");
    let pdf = PdfCreditNoteService::generate(&db, &note.id).await.unwrap();
    let text = pdf_text("note", &pdf).unwrap();
    assert_contains(&text, &["Gutschrift", "Zu Rechnung", inv.invoice_number.as_deref().unwrap(), "EUR 1’000.00"]);
}
