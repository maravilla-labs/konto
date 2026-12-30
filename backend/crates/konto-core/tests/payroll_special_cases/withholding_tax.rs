use konto_core::services::payroll_run_service::PayrollRunService;
use sea_orm::*;

use crate::books::{chf, Books};

async fn booked_to_2279(books: &Books) -> String {
    let query = "SELECT CAST(credit_amount AS TEXT) FROM journal_lines l JOIN accounts a ON a.id = l.account_id \
                 WHERE a.number = 2279";
    let row = books.db.query_one(Statement::from_string(DbBackend::Sqlite, query)).await.unwrap().unwrap();
    row.try_get_by_index(0).unwrap()
}

#[tokio::test]
async fn a_run_with_withholding_tax_can_be_approved() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "5000", "is_quellensteuer = 1, quellensteuer_rate = 10").await;
    books.month(1).await;
    assert_eq!(chf(&booked_to_2279(&books).await), chf("500"));
}

#[tokio::test]
async fn an_account_added_by_hand_is_used() {
    let books = Books::before("withholding_tax_account").await;
    books.sql(
        "INSERT INTO accounts (id, number, name, account_type, is_active, created_at, updated_at) \
         VALUES ('own', 2279, 'Eigenes Konto', 'liability', 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
    )
    .await;
    books.update().await;
    books.person("A", "1980-01-01", "5000", "is_quellensteuer = 1, quellensteuer_rate = 10").await;
    let (run, _) = books.calculate(1).await;
    PayrollRunService::approve(&books.db, &run, "user").await.unwrap();
    assert_eq!(chf(&booked_to_2279(&books).await), chf("500"));
}

/// Kreisschreiben 45 of the ESTV, 6.12: salary 4'800 and allowances of 1'200 are taxed together.
#[tokio::test]
async fn child_allowances_are_taxed() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "4800",
        "is_quellensteuer = 1, quellensteuer_rate = 10, has_children = 1, number_of_children = 1, \
         child_allowance_amount = 1200").await;
    let january = books.month(1).await;
    assert_eq!(january.details.withholding_basis, chf("6000"));
    assert_eq!(january.line.quellensteuer, chf("600"));
    assert_eq!(january.line.gross_salary, chf("4800")); // no social contributions on allowances
    assert_eq!(january.line.payout_amount, january.line.net_salary + chf("1200"));
    assert_eq!(january.notices(), ["withholding_allowance"]);
    assert!(books.month(2).await.notices().is_empty());
}
