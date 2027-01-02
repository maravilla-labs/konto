//! A document that changes between looking up its rate and booking it is not
//! booked, and changing one waits until booking is done.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::*;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

use super::credit_note_service::{self, CreditNoteService};
use super::exchange_rate_service::ExchangeRateService;
use super::expense_service::ExpenseService;
use super::invoice_service::{self, InvoiceService};
use super::{numbering_lock, settling_lock};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, 1, d).unwrap()
}

async fn currency_id(db: &DatabaseConnection, code: &str) -> String {
    currency::Entity::find().filter(currency::Column::Code.eq(code)).one(db).await.unwrap().unwrap().id
}

async fn setup() -> (DatabaseConnection, String) {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let now = Utc::now().naive_utc();
    db.execute_unprepared(&format!(
        "INSERT INTO contacts (id, contact_type, name1, country, language, vat_mode, is_active, created_at, updated_at) \
         VALUES ('client', 'company', 'Kunde GmbH', 'DE', 'de', 'auto', 1, '{now}', '{now}')"
    ))
    .await
    .unwrap();
    let eur = currency_id(&db, "EUR").await;
    let chf = currency_id(&db, "CHF").await;
    for d in [1, 5] {
        ExchangeRateService::create(&db, &eur, &chf, Decimal::new(93, 2), day(d), None).await.unwrap();
    }
    (db, eur)
}

async fn account(db: &DatabaseConnection) -> String {
    account::Entity::find().filter(account::Column::Number.eq(3400)).one(db).await.unwrap().unwrap().id
}

/// Starts `book`, changes the document while it waits for the lock, and lets it go on.
async fn change_meanwhile<T: Send + 'static>(
    db: &DatabaseConnection,
    guard: tokio::sync::MutexGuard<'static, ()>,
    book: impl std::future::Future<Output = Result<T, AppError>> + Send + 'static,
    change: String,
) {
    let booking = tokio::spawn(book);
    tokio::time::sleep(Duration::from_millis(300)).await;
    db.execute_unprepared(&change).await.unwrap();
    drop(guard);
    assert!(matches!(booking.await.unwrap(), Err(AppError::Conflict(_))));
    assert_eq!(journal_entry::Entity::find().count(db).await.unwrap(), 0);
}

#[tokio::test]
async fn an_invoice_whose_date_changed_meanwhile_is_not_sent() {
    let (db, eur) = setup().await;
    let line = invoice_service::LineInput {
        description: "Work".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::ONE_HUNDRED,
        vat_rate_id: None,
        account_id: Some(account(&db).await),
        discount_percent: None,
    };
    let id = InvoiceService::create(
        &db, "client", None, day(5), day(25), None, Some(eur), None, None, vec![line], None, None, None, None, None,
    )
    .await
    .unwrap()
    .id;
    let guard = numbering_lock::lock_numbering().await;
    let (other, invoice) = (db.clone(), id.clone());
    let book = async move { InvoiceService::send_invoice_at(&other, &invoice, None, "u").await };
    change_meanwhile(&db, guard, book, format!("UPDATE invoices SET issue_date = '2027-01-06' WHERE id = '{id}'")).await;
}

#[tokio::test]
async fn a_credit_note_whose_currency_changed_meanwhile_is_not_issued() {
    let (db, eur) = setup().await;
    let line = credit_note_service::LineInput {
        description: "Back".into(),
        quantity: Decimal::ONE,
        unit_price: Decimal::TEN,
        vat_rate_id: None,
        account_id: account(&db).await,
    };
    let id = CreditNoteService::create(&db, "client", None, day(5), Some(eur), None, vec![line], None).await.unwrap().id;
    let chf = currency_id(&db, "CHF").await;
    let guard = numbering_lock::lock_numbering().await;
    let (other, note) = (db.clone(), id.clone());
    let book = async move { CreditNoteService::issue_at(&other, &note, None, "u").await };
    change_meanwhile(&db, guard, book, format!("UPDATE credit_notes SET currency_id = '{chf}' WHERE id = '{id}'")).await;
}

#[tokio::test]
async fn an_expense_whose_date_changed_meanwhile_is_not_approved() {
    let (db, eur) = setup().await;
    let id = ExpenseService::create(&db, None, None, "Tool", Decimal::TEN, &eur, None, day(5), None, None, None)
        .await
        .unwrap()
        .id;
    db.execute_unprepared(&format!("UPDATE expenses SET status = 'pending' WHERE id = '{id}'")).await.unwrap();
    let guard = settling_lock::lock_settling().await;
    let (other, expense) = (db.clone(), id.clone());
    let book = async move { ExpenseService::approve_at(&other, &expense, None, None, "u").await };
    change_meanwhile(&db, guard, book, format!("UPDATE expenses SET expense_date = '2027-01-06' WHERE id = '{id}'")).await;
}

#[tokio::test]
async fn changing_a_document_waits_for_the_booking() {
    let (db, eur) = setup().await;
    let id = ExpenseService::create(&db, None, None, "Tool", Decimal::TEN, &eur, None, day(5), None, None, None)
        .await
        .unwrap()
        .id;
    let guard = settling_lock::lock_settling().await;
    let (other, expense) = (db.clone(), id.clone());
    let change = tokio::spawn(async move {
        ExpenseService::update(&other, &expense, None, None, "Tool", Decimal::TEN, &eur, None, day(6), None, None).await
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!change.is_finished());
    drop(guard);
    change.await.unwrap().unwrap();
}
