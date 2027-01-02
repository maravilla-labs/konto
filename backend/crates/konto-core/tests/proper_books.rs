//! German books keep what was booked (§ 146 (4) AO): posted entries, reversals,
//! locked periods, receipts, changed master data and the invoice as sent. Swiss
//! books behave as before.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_core::auth::jwt::JwtService;
use konto_core::services::account_role::AccountRole;
use konto_core::services::books_service;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::{InvoiceService, LineInput};
use konto_core::services::issued_document_service::{self, Document};
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

/// The year of the tests has to be over, so that it can be locked.
const YEAR: i32 = 2026;

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(YEAR, m, d).unwrap()
}

async fn books(chart: &str) -> DatabaseConnection {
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
            chart: Some(chart.into()),
            ..Default::default()
        },
    };
    SetupService::complete_setup(&db, &JwtService::new("test", 60, 60), input).await.unwrap();
    konto_migration::watch_master_data(&db).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    FiscalYearService::create(&db, "2026", day(1, 1), day(12, 31)).await.unwrap();
    for (id, country) in [("home", "DE"), ("abroad", "FR")] {
        db.execute_unprepared(&format!(
            "INSERT INTO contacts (id, contact_type, name1, country, language, vat_mode, is_active, \
             created_at, updated_at) VALUES ('{id}', 'company', 'Kunde', '{country}', 'de', 'auto', 1, \
             '2026-01-01 00:00:00', '2026-01-01 00:00:00')"
        ))
        .await
        .unwrap();
    }
    db
}

async fn draft(db: &DatabaseConnection, contact: &str, net: i64, rate: Option<&str>) -> String {
    let line = LineInput {
        description: "Beratung".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(net),
        vat_rate_id: rate.map(Into::into),
        account_id: None,
        discount_percent: None,
    };
    InvoiceService::create(
        db, contact, None, day(2, 1), day(3, 1), Some("de".into()), Some("cur-eur".into()), None,
        None, vec![line], None, None, None, None, None,
    )
    .await
    .unwrap()
    .id
}


/// Money from the bank to the cash box, as simple as a booking gets.
async fn entry(db: &DatabaseConnection, date: NaiveDate) -> Result<String, AppError> {
    let bank = AccountRole::VatOwed.account(db).await?.id;
    let other = AccountRole::Receivables.account(db).await?.id;
    let line = |account_id: &str, debit: i64, credit: i64| JournalLineInput {
        account_id: account_id.into(),
        debit_amount: Decimal::from(debit),
        credit_amount: Decimal::from(credit),
        description: None,
        vat_rate_id: None,
    };
    let lines = vec![line(&bank, 100, 0), line(&other, 0, 100)];
    let (entry, _) = JournalService::create(db, date, "Umbuchung", None, None, None, None, lines).await?;
    Ok(entry.id)
}

async fn value(db: &DatabaseConnection, sql: &str) -> String {
    let statement = Statement::from_string(db.get_database_backend(), sql.to_string());
    let row = db.query_one(statement).await.unwrap().unwrap();
    row.try_get_by_index::<String>(0).unwrap()
}

#[tokio::test]
async fn german_books_keep_what_was_booked() {
    let db = books("de-04").await;
    let first = entry(&db, day(1, 10)).await.unwrap();
    let second = entry(&db, day(2, 10)).await.unwrap();
    JournalService::post_entry_as(&db, &second, Some("anna")).await.unwrap();
    JournalService::post_entry(&db, &first).await.unwrap();

    // Numbered in the order of posting, with the person.
    let (posted, _) = JournalService::get_by_id(&db, &second).await.unwrap();
    assert_eq!((posted.posting_number, posted.posted_by.as_deref()), (Some(1), Some("anna")));
    assert!(posted.posted_at.is_some());

    // Not even the database takes a change.
    for sql in [
        "UPDATE journal_entries SET description = 'x'",
        "UPDATE journal_entries SET status = 'draft'",
        "UPDATE journal_lines SET debit_amount = 1",
        "DELETE FROM journal_lines",
        "DELETE FROM journal_entries",
    ] {
        let error = db.execute_unprepared(sql).await.unwrap_err().to_string();
        assert!(error.contains("cannot be changed"), "{sql}: {error}");
    }

    // A draft in the period stops the lock; afterwards nothing is booked there.
    let draft_entry = entry(&db, day(1, 20)).await.unwrap();
    assert!(books_service::lock(&db, day(1, 31)).await.is_err());
    JournalService::post_entry(&db, &draft_entry).await.unwrap();
    books_service::lock(&db, day(1, 31)).await.unwrap();
    assert!(entry(&db, day(1, 31)).await.is_err());
    entry(&db, day(2, 1)).await.unwrap();
    assert!(books_service::lock(&db, day(1, 15)).await.is_err());
    assert!(db.execute_unprepared("UPDATE company_settings SET books_locked_until = NULL").await.is_err());

    // Both sides of a reversal stay; a locked one is reversed in an open day.
    let today = chrono::Local::now().date_naive();
    if today.year() != YEAR {
        let (from, to) = (NaiveDate::from_ymd_opt(today.year(), 1, 1), NaiveDate::from_ymd_opt(today.year(), 12, 31));
        FiscalYearService::create(&db, "today", from.unwrap(), to.unwrap()).await.unwrap();
    }
    let (reversal, _) = JournalService::reverse_entry(&db, &first, "anna").await.unwrap();
    let (original, _) = JournalService::get_by_id(&db, &first).await.unwrap();
    assert_eq!((original.status.as_str(), reversal.status.as_str()), ("posted", "posted"));
    assert_eq!(reversal.reverses_id.as_deref(), Some(first.as_str()));
    assert!(reversal.date >= day(2, 1) && reversal.date.year() >= YEAR);
    assert!(JournalService::reverse_entry(&db, &first, "anna").await.is_err());
    assert!(JournalService::reverse_entry(&db, &reversal.id, "anna").await.is_err());

    // Old and new values of master data are written down, and stay.
    db.execute_unprepared("UPDATE contacts SET name1 = 'Neu' WHERE id = 'home'").await.unwrap();
    let old = value(&db, "SELECT old_values FROM audit_log WHERE entity_type = 'contacts'").await;
    assert_eq!(old, r#"{"name1":"Kunde"}"#);
    assert!(db.execute_unprepared("DELETE FROM audit_log").await.is_err());
    assert!(books_service::ensure_removable(&db, true).await.is_err());
}

#[tokio::test]
async fn the_invoice_as_sent_is_kept() {
    let db = books("de-04").await;
    db.execute_unprepared(
        "UPDATE company_settings SET tax_number = '11/222/33333', register_court = 'Amtsgericht Musterstadt', \
         register_number = 'HRB 1', managing_directors = 'Erika Muster'; \
         UPDATE contacts SET address = 'Weg 2', postal_code = '20000', city = 'Ort'",
    )
    .await
    .unwrap();
    let id = draft(&db, "home", 100, Some("vat-de19")).await;
    konto_core::services::german_invoice::set_service_period(&db, &id, Some(day(1, 31)), None).await.unwrap();
    InvoiceService::send_invoice(&db, &id, "user").await.unwrap();
    let sent = issued_document_service::pdf(&db, Document::Invoice, &id, false).await.unwrap();
    db.execute_unprepared("UPDATE contacts SET name1 = 'Umbenannt'").await.unwrap();
    let later = issued_document_service::pdf(&db, Document::Invoice, &id, false).await.unwrap();
    assert!(sent == later, "the sent file is handed out again");
    assert!(db.execute_unprepared("DELETE FROM issued_documents").await.is_err());

    // Cancelling keeps both bookings.
    InvoiceService::cancel_invoice(&db, &id, "user").await.unwrap();
    let count = value(&db, "SELECT CAST(COUNT(*) AS TEXT) FROM journal_entries WHERE status = 'posted'").await;
    assert_eq!(count, "2");
}

#[tokio::test]
async fn swiss_books_behave_as_before() {
    let db = books("ch-kmu").await;
    let id = entry(&db, day(1, 10)).await.unwrap();
    JournalService::post_entry(&db, &id).await.unwrap();
    assert!(books_service::lock(&db, day(1, 31)).await.is_err());
    let (reversal, _) = JournalService::reverse_entry(&db, &id, "user").await.unwrap();
    assert_eq!(reversal.status, "reversed");
    db.execute_unprepared("UPDATE journal_entries SET description = 'x'").await.unwrap();
    db.execute_unprepared("UPDATE contacts SET name1 = 'Neu'").await.unwrap();
    assert!(books_service::ensure_removable(&db, true).await.is_ok());
}
