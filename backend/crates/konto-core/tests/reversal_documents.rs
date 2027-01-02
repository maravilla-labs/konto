//! A booking a document stands on is not reversed by hand; the booking of a
//! payment is, and its document opens again.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_core::auth::jwt::JwtService;
use konto_core::services::credit_note_service::{self, CreditNoteService};
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::{self, InvoiceService};
use konto_core::services::journal_service::JournalService;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_db::entities::{account, currency};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const USER: &str = "user";

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, d).unwrap()
}

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    account::Entity::find().filter(account::Column::Number.eq(number)).one(db).await.unwrap().unwrap().id
}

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
        company: CompanyInput { legal_name: "Muster".into(), chart: None, ..Default::default() },
    };
    SetupService::complete_setup(&db, &JwtService::new("test", 60, 60), input).await.unwrap();
    db.execute_unprepared(
        "DELETE FROM fiscal_periods; DELETE FROM fiscal_years;
         INSERT INTO contacts (id, contact_type, name1, country, language, vat_mode, is_active, created_at, updated_at)
         VALUES ('client', 'company', 'Kunde AG', 'CH', 'de', 'auto', 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
    )
    .await
    .unwrap();
    FiscalYearService::create(&db, "2026", day(1, 1), day(12, 31)).await.unwrap();
    db
}

async fn francs(db: &DatabaseConnection) -> String {
    currency::Entity::find().filter(currency::Column::Code.eq("CHF")).one(db).await.unwrap().unwrap().id
}

async fn bank(db: &DatabaseConnection) -> String {
    let id = account_id(db, 1020).await;
    db.execute_unprepared(&format!(
        "INSERT INTO bank_accounts (id, name, bank_name, iban, account_id, is_default, created_at, updated_at) VALUES \
         ('bank', 'Main', 'Musterbank', 'CH9300762011623852957', '{id}', 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00')"
    ))
    .await
    .unwrap();
    "bank".into()
}

async fn invoice(db: &DatabaseConnection) -> konto_db::entities::invoice::Model {
    let line = invoice_service::LineInput {
        description: "Beratung".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(100),
        vat_rate_id: None,
        account_id: Some(account_id(db, 3400).await),
        discount_percent: None,
    };
    let chf = Some(francs(db).await);
    let inv = InvoiceService::create(
        db, "client", None, day(2, 1), day(3, 1), None, chf, None, None, vec![line], None, None, None, None, None,
    )
    .await
    .unwrap();
    InvoiceService::send_invoice(db, &inv.id, USER).await.unwrap()
}

async fn invoice_now(db: &DatabaseConnection, id: &str) -> konto_db::entities::invoice::Model {
    konto_db::entities::invoice::Entity::find_by_id(id).one(db).await.unwrap().unwrap()
}

async fn refused(db: &DatabaseConnection, entry: &str) -> &'static str {
    match JournalService::reverse_by_hand(db, entry, USER).await {
        Err(AppError::Refused { code, .. }) => code,
        other => panic!("not refused: {other:?}"),
    }
}

#[tokio::test]
async fn invoice_credit_note_and_expense_bookings_are_undone_on_the_document() {
    let db = books().await;
    let inv = invoice(&db).await;
    let booking = inv.journal_entry_id.clone().unwrap();
    assert_eq!(refused(&db, &booking).await, "entry_of_invoice");

    let line = credit_note_service::LineInput {
        description: "Rabatt".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::from(10),
        vat_rate_id: None,
        account_id: account_id(&db, 3400).await,
    };
    let chf = Some(francs(&db).await);
    let note = CreditNoteService::create(&db, "client", Some(inv.id.clone()), day(2, 5), chf.clone(), None, vec![line], None)
        .await
        .unwrap();
    let note = CreditNoteService::issue(&db, &note.id, USER).await.unwrap();
    assert_eq!(refused(&db, &note.journal_entry_id.clone().unwrap()).await, "entry_of_credit_note");

    let exp = ExpenseService::create(
        &db, None, None, "Hosting", Decimal::from(50), &francs(&db).await, None, day(2, 1), None, None, None,
    )
    .await
    .unwrap();
    let exp = ExpenseService::approve(&db, &exp.id, None, USER).await.unwrap();
    assert_eq!(refused(&db, &exp.journal_entry_id.clone().unwrap()).await, "entry_of_expense");

    // Once the document let go of it, there is nothing left to refuse.
    CreditNoteService::cancel(&db, &note.id, USER).await.unwrap();
    InvoiceService::cancel_invoice(&db, &inv.id, USER).await.unwrap();
    assert!(JournalService::reverse_by_hand(&db, &booking, USER).await.is_err());
}

#[tokio::test]
async fn reversing_the_booking_of_a_payment_opens_the_document_again() {
    let db = books().await;
    let bank = bank(&db).await;

    // Marked as paid: no payment row, only the entry on the invoice.
    let marked = invoice(&db).await;
    let paid = InvoiceService::mark_paid(&db, &marked.id, day(2, 10), &bank, None, USER).await.unwrap();
    JournalService::reverse_by_hand(&db, &paid.payment_journal_entry_id.unwrap(), USER).await.unwrap();
    let now = invoice_now(&db, &marked.id).await;
    assert_ne!(now.status, "paid");
    assert_eq!(now.payment_journal_entry_id, None);

    let parts = invoice(&db).await;
    let mut entries = Vec::new();
    for amount in [40, 60] {
        let payment = InvoiceService::record_payment(
            &db, &parts.id, Decimal::from(amount), day(2, 12), &bank, None, None, None, USER,
        )
        .await
        .unwrap();
        entries.push(payment.journal_entry_id.unwrap());
    }
    assert_eq!(invoice_now(&db, &parts.id).await.status, "paid");
    JournalService::reverse_by_hand(&db, &entries[0], USER).await.unwrap();
    assert_eq!(invoice_now(&db, &parts.id).await.status, "partial");
    let left = InvoiceService::list_payments(&db, &parts.id).await.unwrap();
    assert_eq!(left.iter().map(|p| p.amount).sum::<Decimal>(), Decimal::from(60));

    let exp = ExpenseService::create(
        &db, None, None, "Hosting", Decimal::from(50), &francs(&db).await, None, day(2, 1), None, None, None,
    )
    .await
    .unwrap();
    let exp = ExpenseService::approve(&db, &exp.id, None, USER).await.unwrap();
    let from = account_id(&db, 1020).await;
    let exp = ExpenseService::pay(&db, &exp.id, &from, day(2, 20), None, USER).await.unwrap();
    let payment = exp.payment_journal_entry_id.clone().unwrap();
    JournalService::reverse_by_hand(&db, &payment, USER).await.unwrap();
    let now = konto_db::entities::expense::Entity::find_by_id(&exp.id).one(&db).await.unwrap().unwrap();
    assert_eq!((now.status.as_str(), now.payment_journal_entry_id), ("approved", None));
    // And can be cancelled now.
    ExpenseService::cancel(&db, &now.id, USER).await.unwrap();
}
