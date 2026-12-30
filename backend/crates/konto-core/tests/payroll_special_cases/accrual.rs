//! The 13th salary booked month by month.

use konto_core::services::payroll_accrual_status::{catch_up, status};
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::payroll_thirteenth::Fixed;
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, DbBackend, Statement};

use crate::books::{chf, sum, Books, Line, YEAR};

/// Debit less credit of an account over all posted entries, in centimes.
async fn balance(books: &Books, account: i32) -> Decimal {
    let sql = format!(
        "SELECT CAST(ROUND(COALESCE(SUM(l.debit_amount - l.credit_amount), 0) * 100) AS INTEGER) AS cents \
         FROM journal_lines l JOIN accounts a ON a.id = l.account_id \
         JOIN journal_entries e ON e.id = l.journal_entry_id WHERE a.number = {account} AND e.status = 'posted'"
    );
    let row = books.db.query_one(Statement::from_string(DbBackend::Sqlite, sql)).await.unwrap().unwrap();
    Decimal::new(row.try_get("", "cents").unwrap(), 2)
}

/// The 13th salary still to pay, with contributions, as booked.
async fn owed(books: &Books) -> Decimal {
    -balance(books, 2300).await
}

/// Paid once in December, booked monthly when `accrual`.
async fn books(accrual: bool) -> Books {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000", "annual_salary_13th = 1").await;
    books.rules(&format!(
        "thirteenth_payment = 'once', thirteenth_month = 12, thirteenth_accrual = {}",
        i32::from(accrual)
    ))
    .await;
    books
}

/// The employer's contributions that the payment of the 13th carries: all but the pension fund.
fn contributions(line: &Line) -> Decimal {
    let l = &line.line;
    l.ahv_employer + l.alv_employer + l.fak_employer + l.bu_employer + l.ktg_employer
}

#[tokio::test]
async fn a_twelfth_is_booked_each_month_and_released_with_the_payment() {
    let plain = books(false).await;
    let monthly = books(true).await;
    let without = plain.months(1..=11).await;
    let with = monthly.months(1..=11).await;
    // Payslips and contributions do not change.
    for (a, b) in without.iter().zip(&with) {
        assert_eq!(a.line.payout_amount, b.line.payout_amount);
        assert_eq!(a.line.total_employer_cost, b.line.total_employer_cost);
    }
    let per_month = chf("500") + (contributions(&with[0]) * chf("500") / chf("6000")).round_dp(2);
    let after_november = owed(&monthly).await;
    assert!((after_november - per_month * chf("11")).abs() < chf("0.1"), "{after_november}");
    assert_eq!(balance(&monthly, 5000).await, chf("66000") + chf("5500"));
    assert_eq!(owed(&plain).await, chf("0"));

    plain.month(12).await;
    let december = monthly.month(12).await;
    assert_eq!(december.thirteenth(), chf("6000"));
    // Nothing is owed any more, and over the year the expense is the same.
    assert_eq!(owed(&monthly).await, chf("0"));
    for account in [5000, 5700, 5720] {
        assert_eq!(balance(&monthly, account).await, balance(&plain, account).await, "{account}");
    }
    let by_year = sum(&with, |l| l.line.gross_salary) + december.line.gross_salary;
    assert_eq!(balance(&monthly, 5000).await, by_year);
}

#[tokio::test]
async fn switched_on_during_the_year_the_earlier_months_are_offered_once() {
    let books = books(false).await;
    books.months(1..=4).await;
    books.rules("thirteenth_accrual = 1").await;
    books.month(5).await;
    // Only May is booked by itself.
    let may = owed(&books).await;
    assert!(may > chf("500") && may < chf("700"), "{may}");
    let now = status(&books.db).await.unwrap();
    let offered = now.catch_up();
    assert!((offered - may * chf("4")).abs() < chf("0.1"), "{offered}");
    // The amount must be the one that was seen.
    assert!(catch_up(&books.db, offered + chf("1"), "user").await.is_err());
    let after = catch_up(&books.db, offered, "user").await.unwrap();
    assert_eq!(after.catch_up(), chf("0"));
    assert_eq!(owed(&books).await, may + offered);
    assert!(catch_up(&books.db, offered, "user").await.is_err());
}

#[tokio::test]
async fn without_the_catch_up_no_more_is_released_than_was_booked() {
    let books = books(false).await;
    books.months(1..=10).await;
    books.rules("thirteenth_accrual = 1").await;
    books.months(11..=12).await;
    assert_eq!(owed(&books).await, chf("0"));
}

#[tokio::test]
async fn a_13th_paid_in_the_next_year_stays_owed_over_the_year_end() {
    let books = books(true).await;
    books.months(1..=11).await;
    let (december, _) = books.calculate(12).await;
    let nothing = Some(Fixed { amount: Decimal::ZERO, previous_year: false });
    PayrollRunService::set_thirteenth(&books.db, &december, "A", nothing).await.unwrap();
    PayrollRunService::approve(&books.db, &december, "user").await.unwrap();
    let owed_at_year_end = owed(&books).await;
    assert!(owed_at_year_end > chf("6000"), "{owed_at_year_end}");

    // January of the next year pays it, marked as last year's.
    books.sql(&format!(
        "INSERT INTO fiscal_years (id, name, start_date, end_date, status, created_at, updated_at) VALUES \
         ('next', '{0}', '{0}-01-01', '{0}-12-31', 'open', '2026-01-01 00:00:00', '2026-01-01 00:00:00')",
        YEAR + 1
    ))
    .await;
    konto_core::services::payroll_settings_service::PayrollSettingsService::create_year(&books.db, YEAR + 1)
        .await
        .unwrap();
    let run = PayrollRunService::create(&books.db, 1, YEAR + 1).await.unwrap();
    PayrollRunService::calculate(&books.db, &run.id).await.unwrap();
    let last_year = Some(Fixed { amount: chf("6000"), previous_year: true });
    PayrollRunService::set_thirteenth(&books.db, &run.id, "A", last_year).await.unwrap();
    PayrollRunService::approve(&books.db, &run.id, "user").await.unwrap();
    // Only January of the new year is owed now.
    let january = owed(&books).await;
    assert!(january > chf("500") && january < chf("700"), "{january}");

    // It does not count against the new year's 13th salary.
    for month in 2..=12 {
        let run = PayrollRunService::create(&books.db, month, YEAR + 1).await.unwrap();
        PayrollRunService::calculate(&books.db, &run.id).await.unwrap();
        PayrollRunService::approve(&books.db, &run.id, "user").await.unwrap();
        if month == 12 {
            let (_, lines) = PayrollRunService::get_with_lines(&books.db, &run.id).await.unwrap();
            assert_eq!(Line::new(lines[0].clone()).thirteenth(), chf("6000"));
        }
    }
    assert_eq!(owed(&books).await, chf("0"));
}

#[tokio::test]
async fn switched_off_again_the_liability_is_released_with_the_payment() {
    let books = books(true).await;
    books.months(1..=6).await;
    books.rules("thirteenth_accrual = 0").await;
    books.months(7..=11).await;
    let kept = owed(&books).await;
    assert!(kept > chf("3000") && kept < chf("4000"), "{kept}");
    books.month(12).await;
    assert_eq!(owed(&books).await, chf("0"));
}
