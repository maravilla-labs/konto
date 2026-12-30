//! Whatever a person types shows up in the PDFs as typed and never breaks them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use konto_core::services::annual_report_note_service::AnnualReportNoteService;
use konto_core::services::document_service::DocumentService;
use konto_core::services::invoice_service::{self, InvoiceService};
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::pdf_annual_report::PdfAnnualReportService;
use konto_core::services::pdf_document::PdfDocumentService;
use konto_core::services::pdf_invoice::PdfInvoiceService;
use konto_core::services::pdf_lohnausweis::PdfLohnausweisService;
use konto_core::services::pdf_payslip::PdfPayslipService;
use konto_core::services::settings_service::SettingsService;
use konto_migration::Migrator;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

/// Each of these once broke a document or changed what it said.
const AWKWARD: [&str; 9] = [
    "A ] B [ C",
    "= Title",
    "- x",
    "https://a.b//c",
    "`x`",
    "~ y",
    "$5 #let",
    "\"q\" \\ 'r'",
    "1. -- ...",
];

async fn sql(db: &DatabaseConnection, statement: &str, values: Vec<Value>) {
    let statement = Statement::from_sql_and_values(DbBackend::Sqlite, statement, values);
    db.execute(statement).await.unwrap();
}

async fn books() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    SettingsService::get_or_create(&db).await.unwrap();
    db.execute_unprepared(
        "DELETE FROM fiscal_years; \
         UPDATE company_settings SET ui_language = 'de'; \
         INSERT INTO users (id, email, password_hash, full_name, role_id, is_active, language, created_at, updated_at) \
         VALUES ('user', 'user@example.com', '-', 'Erika Muster', 'role-admin', 1, 'de', '2026-01-01 00:00:00', \
         '2026-01-01 00:00:00')",
    )
    .await
    .unwrap();
    db
}

/// The words of a PDF with single spaces, if `pdftotext` is installed.
fn words(name: &str, pdf: &[u8]) -> Option<String> {
    let path = std::env::temp_dir().join(format!("konto-text-{name}-{}.pdf", std::process::id()));
    std::fs::write(&path, pdf).unwrap();
    let out = std::process::Command::new("pdftotext").arg("-raw").arg(&path).arg("-").output();
    std::fs::remove_file(&path).unwrap();
    out.ok().map(|o| squeeze(&String::from_utf8(o.stdout).unwrap()))
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_shows(name: &str, pdf: &[u8], parts: &[&str]) {
    let Some(text) = words(name, pdf) else { return };
    for part in parts {
        assert!(text.contains(&squeeze(part)), "{part} is missing in the {name}:\n{text}");
    }
}

#[tokio::test]
async fn payslip_and_salary_certificate_show_the_text_as_typed() {
    let db = books().await;
    for (at, awkward) in AWKWARD.iter().enumerate() {
        let id = format!("e{at}");
        sql(&db,
            "INSERT INTO employees (id, first_name, last_name, ahv_number, date_of_birth, street, postal_code, \
             city, country, iban, employment_start, employment_percentage, gross_monthly_salary, status, \
             created_at, updated_at) VALUES ($1, 'Erika', $2, '756.1234.5678.97', '1980-01-01', $2, '3000', $2, \
             'CH', 'CH9300762011623852957', '2020-01-01', 100, 5000, 'active', '2026-01-01 00:00:00', \
             '2026-01-01 00:00:00')",
            vec![id.clone().into(), (*awkward).into()]).await;
    }
    sql(&db, "UPDATE company_settings SET legal_name = $1, street = $2", vec![AWKWARD[0].into(), AWKWARD[2].into()]).await;
    let run = PayrollRunService::create(&db, 1, 2027).await.unwrap();
    PayrollRunService::calculate(&db, &run.id).await.unwrap();
    PayrollRunService::approve(&db, &run.id, "user").await.unwrap();
    for (at, awkward) in AWKWARD.iter().enumerate() {
        let id = format!("e{at}");
        let slip = PdfPayslipService::generate(&db, &run.id, &id).await.unwrap();
        assert_shows("payslip", &slip, &[awkward, AWKWARD[0], AWKWARD[2]]);
        let certificate = PdfLohnausweisService::generate(&db, 2027, &id).await.unwrap();
        assert_shows("certificate", &certificate, &[awkward, AWKWARD[0], AWKWARD[2]]);
    }
}

async fn contact(db: &DatabaseConnection, name: &str, address: &str) {
    sql(db,
        "INSERT INTO contacts (id, contact_type, name1, address, postal_code, city, country, language, vat_mode, \
         is_active, created_at, updated_at) VALUES ('customer', 'company', $1, $2, '8000', 'Ort', 'CH', 'de', \
         'auto', 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
        vec![name.into(), address.into()]).await;
}

#[tokio::test]
async fn invoices_show_the_text_as_typed() {
    let db = books().await;
    contact(&db, AWKWARD[0], AWKWARD[3]).await;
    sql(&db, "UPDATE company_settings SET legal_name = $1, street = $2, city = $3",
        vec![AWKWARD[6].into(), AWKWARD[7].into(), AWKWARD[1].into()]).await;
    let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
    // A leading "- " or "1. " makes a list in a description; the rest is shown as typed.
    let lines = AWKWARD
        .iter()
        .map(|awkward| invoice_service::LineInput {
            description: format!("Item {awkward}"),
            quantity: 1.into(),
            unit_price: 10.into(),
            vat_rate_id: None,
            account_id: None,
            discount_percent: None,
        })
        .collect();
    let notes = Some(format!("{}\n{}", AWKWARD[1], AWKWARD[3]));
    let invoice = InvoiceService::create(
        &db, "customer", None, day, day, None, None, None, None, lines, notes, Some(AWKWARD[5].into()), None,
        None, None,
    )
    .await
    .unwrap();
    let pdf = PdfInvoiceService::generate(&db, &invoice.id).await.unwrap();
    let mut expected: Vec<String> = AWKWARD.iter().map(|a| format!("Item {a}")).collect();
    expected.extend([0, 1, 3, 5, 6, 7].map(|at| AWKWARD[at].to_string()));
    assert_shows("invoice", &pdf, &expected.iter().map(String::as_str).collect::<Vec<_>>());
}

#[tokio::test]
async fn quotes_and_contracts_show_the_text_as_typed() {
    let db = books().await;
    contact(&db, AWKWARD[0], AWKWARD[3]).await;
    let blocks: Vec<_> = AWKWARD
        .iter()
        .flat_map(|a| {
            [
                serde_json::json!({"type": "h2", "data": {"text": a}}),
                serde_json::json!({"type": "p", "data": {"text": a}}),
            ]
        })
        .collect();
    let content = serde_json::json!({ "blocks": blocks }).to_string();
    let document = DocumentService::create(
        &db, "contract", "Vertrag", "customer", None, None, &content, None, None, None, vec![], None,
    )
    .await
    .unwrap();
    let pdf = PdfDocumentService::generate(&db, &document.id).await.unwrap();
    assert_shows("document", &pdf, &AWKWARD);
}

#[tokio::test]
async fn the_annual_report_shows_the_text_as_typed() {
    let db = books().await;
    db.execute_unprepared(
        "INSERT INTO fiscal_years (id, name, start_date, end_date, status, created_at, updated_at) VALUES \
         ('year', '2027', '2027-01-01', '2027-12-31', 'open', '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
    )
    .await
    .unwrap();
    sql(&db, "UPDATE company_settings SET legal_name = $1, city = $2", vec![AWKWARD[0].into(), AWKWARD[1].into()]).await;
    for (at, awkward) in AWKWARD.iter().enumerate() {
        let content = serde_json::json!({ "text": awkward }).to_string();
        AnnualReportNoteService::upsert_section(&db, "year", &format!("n{at}"), &content, Some(awkward), None)
            .await
            .unwrap();
    }
    let pdf = PdfAnnualReportService::generate(&db, "year").await.unwrap();
    assert_shows("annual report", &pdf, &AWKWARD);
}
