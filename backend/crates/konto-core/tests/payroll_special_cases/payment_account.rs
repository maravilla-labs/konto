//! Which ledger account the salaries leave from.

use konto_core::services::payroll_run_service::PayrollRunService;

use crate::books::{chf, Books};

async fn credited(books: &Books, run: &str, account: i32) -> rust_decimal::Decimal {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};
    let sql = format!(
        "SELECT COALESCE(SUM(l.credit_amount), 0) + 0.0 AS total FROM journal_lines l \
         JOIN accounts a ON a.id = l.account_id JOIN payroll_runs r ON r.journal_entry_id = l.journal_entry_id \
         WHERE a.number = {account} AND r.id = '{run}'"
    );
    let row = books.db.query_one(Statement::from_string(DbBackend::Sqlite, sql)).await.unwrap().unwrap();
    let total: f64 = row.try_get("", "total").unwrap();
    total.to_string().parse().unwrap()
}

/// A second bank in the books: ledger account 1097 and a bank account for it.
async fn second_bank(books: &Books, ledger_account: &str) {
    books.sql(
        "INSERT INTO accounts (id, number, name, account_type, is_active, created_at, updated_at) \
         VALUES ('second', 1097, 'Lohnbank', 'asset', 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
    )
    .await;
    books.sql(&format!(
        "INSERT INTO bank_accounts (id, name, bank_name, iban, account_id, is_default, created_at, updated_at) \
         VALUES ('pay', 'Lohnkonto', 'Musterbank', 'CH4889144123456789012', {ledger_account}, 0, \
         '2026-01-01 00:00:00', '2026-01-01 00:00:00')"
    ))
    .await;
    books.sql("UPDATE payroll_settings SET payment_bank_account_id = 'pay'").await;
}

#[tokio::test]
async fn salaries_leave_from_the_account_chosen_in_the_settings() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000", "").await;
    // Without a chosen account: 1020, as before.
    let (first, lines) = books.calculate(1).await;
    PayrollRunService::approve(&books.db, &first, "user").await.unwrap();
    assert_eq!(credited(&books, &first, 1020).await, lines[0].line.payout_amount);

    second_bank(&books, "'second'").await;
    let (second, lines) = books.calculate(2).await;
    PayrollRunService::approve(&books.db, &second, "user").await.unwrap();
    assert_eq!(credited(&books, &second, 1097).await, lines[0].line.payout_amount);
    assert_eq!(credited(&books, &second, 1020).await, chf("0"));
    // The approved month keeps its booking.
    assert!(credited(&books, &first, 1020).await > chf("0"));
}

#[tokio::test]
async fn a_payment_account_without_a_ledger_account_stops_the_approval() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000", "").await;
    second_bank(&books, "NULL").await;
    let (run, _) = books.calculate(1).await;
    let error = PayrollRunService::approve(&books.db, &run, "user").await.unwrap_err().to_string();
    assert!(error.contains("Lohnkonto") && error.contains("ledger account"), "{error}");
    assert_eq!(PayrollRunService::get(&books.db, &run).await.unwrap().status, "calculated");
}
