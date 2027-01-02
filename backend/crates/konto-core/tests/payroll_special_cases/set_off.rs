//! A set-off is neither a difference of the month nor left without an account.

use crate::books::{chf, Books, YEAR};
use konto_core::services::payroll_correction::PayrollCorrectionService as Corrections;
use konto_core::services::payroll_debt::outstanding;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_db::entities::journal_line::Entity as JournalLine;
use konto_db::entities::account::Entity as Account;
use rust_decimal::Decimal;
use sea_orm::EntityTrait;

/// Correct a month of one person to another salary.
async fn correct(books: &Books, person: &str, month: i32, salary: &str) {
    let salary = Some(chf(salary));
    let rows = Corrections::preview(&books.db, YEAR, month, Some(person), salary, &[]).await.unwrap();
    let paid = rows[0].difference.payout_amount;
    Corrections::confirm(&books.db, YEAR, month, person, salary, paid, &[], false, None, "u").await.unwrap();
}

/// Calculate a month, set off what `person` owes, and approve.
async fn month_with_set_off(books: &Books, month: i32, person: &str, amount: &str) {
    let (run, _) = books.calculate(month).await;
    PayrollRunService::set_off(&books.db, &run, person, Some(chf(amount))).await.unwrap();
    PayrollRunService::approve(&books.db, &run, "user").await.unwrap();
}

async fn unchanged(books: &Books, month: i32) {
    let rows = Corrections::preview(&books.db, YEAR, month, Some("A"), None, &[]).await.unwrap();
    assert!(rows[0].difference.is_zero(), "month {month}: {:?}", rows[0].difference);
}

/// A owes money from January, corrected down after it was paid.
async fn owing() -> Books {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.month(1).await;
    correct(&books, "A", 1, "1000").await;
    books.set("A", "employment_end = '2027-01-31'").await;
    books.month(2).await;
    books.set("A", "employment_end = NULL").await;
    assert!(outstanding(&books.db).await.unwrap().contains_key("A"));
    books
}

#[tokio::test]
async fn a_month_with_a_set_off_has_no_difference() {
    let books = owing().await;
    month_with_set_off(&books, 3, "A", "200").await;
    unchanged(&books, 3).await;
    // With an earlier correction paid in the same run.
    correct(&books, "A", 3, "6100").await;
    month_with_set_off(&books, 4, "A", "150").await;
    unchanged(&books, 4).await;
    unchanged(&books, 3).await;
}

#[tokio::test]
async fn a_month_with_a_new_debt_has_no_difference() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "bvg_insured = 1").await;
    books.sql("INSERT INTO employee_leaves (id, employee_id, start_date, end_date, bvg_continues, created_at) \
               VALUES ('l', 'A', '2027-01-01', '2027-01-31', 1, '2027-01-01 00:00:00')").await;
    books.month(1).await;
    assert!(outstanding(&books.db).await.unwrap().contains_key("A"));
    unchanged(&books, 1).await;
}

#[tokio::test]
async fn a_new_debt_and_a_set_off_in_one_run_are_booked_on_accounts() {
    let books = owing().await;
    books.person("B", "1990-05-10", "6000", "").await;
    books.months(3..=3).await;
    correct(&books, "B", 3, "1000").await;
    books.set("B", "employment_end = '2027-03-31'").await;
    month_with_set_off(&books, 4, "A", "200").await;

    let accounts = Account::find().all(&books.db).await.unwrap();
    let lines = JournalLine::find().all(&books.db).await.unwrap();
    assert!(lines.iter().all(|l| accounts.iter().any(|a| a.id == l.account_id)));
    let mut entries: Vec<&str> = lines.iter().map(|l| l.journal_entry_id.as_str()).collect();
    entries.sort_unstable();
    entries.dedup();
    for entry in entries {
        let sum: Decimal = lines.iter().filter(|l| l.journal_entry_id == entry)
            .map(|l| l.debit_amount - l.credit_amount).sum();
        assert_eq!(sum, chf("0"));
    }
    let owed = outstanding(&books.db).await.unwrap();
    let clearing = accounts.iter().find(|a| a.number == 1091).unwrap();
    let booked: Decimal = lines.iter().filter(|l| l.account_id == clearing.id)
        .map(|l| l.debit_amount - l.credit_amount).sum();
    assert_eq!(booked, owed.values().copied().sum());
}
