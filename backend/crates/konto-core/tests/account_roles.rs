//! Which accounts Konto books to by itself, and how they can be changed.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_common::enums::AccountType;
use konto_core::services::account_role::AccountRole;
use konto_core::services::account_service::AccountService;
use konto_core::services::default_account_service::DefaultAccountService;
use konto_core::services::expense_service::ExpenseService;
use konto_db::entities::{account, currency, journal_line};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

async fn database(steps: Option<u32>) -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, steps).await.unwrap();
    db
}

async fn new_account(db: &DatabaseConnection, number: i32, t: Option<AccountType>) -> account::Model {
    AccountService::create(db, number, "Neu", None, None, None, t).await.unwrap()
}

async fn choose(db: &DatabaseConnection, role: AccountRole, id: &str) -> Result<(), String> {
    let done = DefaultAccountService::update(db, role.key(), Some(id.to_string())).await;
    done.map(|_| ()).map_err(|e| e.to_string())
}

async fn approved_expense(db: &DatabaseConnection) -> String {
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let chf = currency::Entity::find().filter(currency::Column::Code.eq("CHF"));
    let chf = chf.one(db).await.unwrap().unwrap().id;
    let date = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
    let e = ExpenseService::create(
        db, None, None, "Bill", Decimal::from(100), &chf, None, date, None, None, None,
    )
    .await
    .unwrap();
    ExpenseService::approve(db, &e.id, None, "user").await.unwrap().id
}

#[tokio::test]
async fn a_new_database_has_an_account_for_every_role_it_needs() {
    let db = database(None).await;
    for role in AccountRole::ALL {
        let found = role.find(&db).await.unwrap().map(|a| a.number);
        // Not in the chart; they are only missed when such an entry is made.
        let missing = [AccountRole::ReminderFees, AccountRole::OwedWithholdingTax].contains(&role);
        assert_eq!(found.is_none(), missing, "{role:?} {found:?}");
        assert_eq!(AccountRole::from_key(role.key()), Some(role));
    }
    // Without a choice 8000 serves as long as there is no 8590.
    let first = new_account(&db, 8000, None).await;
    assert_eq!(AccountRole::ReminderFees.account(&db).await.unwrap().id, first.id);
    let second = new_account(&db, 8590, None).await;
    assert_eq!(AccountRole::ReminderFees.account(&db).await.unwrap().id, second.id);
}

#[tokio::test]
async fn an_upgrade_ignores_choices_that_never_had_an_effect() {
    let before = Migrator::migrations().iter().position(|m| m.name().contains("_000106_")).unwrap();
    let db = database(Some(before as u32)).await;
    db.execute_unprepared(
        "UPDATE default_accounts SET account_id = 'acct-1192' WHERE setting_key = 'ar_account'; \
         UPDATE default_accounts SET account_id = NULL WHERE setting_key = 'vat_payable'; \
         UPDATE default_accounts SET account_id = 'acct-3680' WHERE setting_key = 'revenue_default'",
    )
    .await
    .unwrap();
    Migrator::up(&db, None).await.unwrap();
    for (role, number) in [
        (AccountRole::Receivables, 1100), // the choice was not used
        (AccountRole::VatOwed, 2200),
        (AccountRole::Expense, 4400), // the setting said 4000
        (AccountRole::Revenue, 3680), // this choice was used
    ] {
        assert_eq!(role.account(&db).await.unwrap().number, number, "{role:?}");
    }
}

#[tokio::test]
async fn bookings_follow_the_chosen_account() {
    let db = database(None).await;
    let costs = new_account(&db, 4999, None).await;
    choose(&db, AccountRole::Expense, &costs.id).await.unwrap();
    approved_expense(&db).await;
    let line = journal_line::Entity::find().filter(journal_line::Column::AccountId.eq(&costs.id));
    assert_eq!(line.one(&db).await.unwrap().unwrap().debit_amount, Decimal::from(100));
}

#[tokio::test]
async fn choices_that_would_break_the_books_are_refused() {
    let db = database(None).await;
    let other = new_account(&db, 2001, None).await;
    let error = choose(&db, AccountRole::Receivables, &other.id).await.unwrap_err();
    assert!(error.contains("wrong type"), "{error}");
    assert!(choose(&db, AccountRole::Receivables, "nothing").await.is_err());

    // One refused choice keeps the others from being saved.
    let both = [("vat_payable", "acct-2201"), ("ar_account", other.id.as_str())];
    let both = both.map(|(k, id)| (k.to_string(), Some(id.to_string()))).to_vec();
    assert!(DefaultAccountService::bulk_update(&db, both).await.is_err());
    assert_eq!(AccountRole::VatOwed.account(&db).await.unwrap().number, 2200);

    let expense = approved_expense(&db).await;
    let error = choose(&db, AccountRole::Payables, &other.id).await.unwrap_err();
    assert!(error.contains("unpaid"), "{error}");
    let date = NaiveDate::from_ymd_opt(2027, 1, 6).unwrap();
    ExpenseService::pay(&db, &expense, "acct-1000", date, None, "user").await.unwrap();
    choose(&db, AccountRole::Payables, &other.id).await.unwrap();

    let error = AccountService::delete(&db, &other.id).await.unwrap_err().to_string();
    assert!(error.contains("ap_account"), "{error}");
}

#[tokio::test]
async fn a_type_can_be_given_and_otherwise_follows_the_number() {
    let db = database(None).await;
    let a = new_account(&db, 1050, None).await;
    assert_eq!((a.account_type.as_str(), a.account_class.as_str()), ("asset", "cash"));
    let b = new_account(&db, 7000, Some(AccountType::Revenue)).await;
    assert_eq!((b.account_type.as_str(), b.account_class.as_str()), ("revenue", "revenue"));
}
