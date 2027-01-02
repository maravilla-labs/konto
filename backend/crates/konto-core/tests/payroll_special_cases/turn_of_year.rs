//! A month of last year calculated again: only real changes show, and what is
//! settled follows the month of payment.

use crate::books::{chf, Books};
use konto_core::services::payroll_correction::{CorrectionRow, PayrollCorrectionService as Corrections};
use rust_decimal::Decimal;

/// December 2026 approved; 2027 has other rates.
async fn december(more: &str) -> Books {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", more).await;
    books.month_in(2026, 12).await;
    books.sql("UPDATE payroll_settings SET ahv_iv_eo_rate_employee = 6, alv_rate_employee = 2, \
               nbu_rate_employee = 3 WHERE year = 2027").await;
    books
}

async fn preview(books: &Books, salary: Option<Decimal>) -> CorrectionRow {
    Corrections::preview(&books.db, 2026, 12, Some("A"), salary, &[]).await.unwrap().remove(0)
}

#[tokio::test]
async fn new_rates_alone_change_nothing() {
    for left in [false, true] {
        let books = december("").await;
        if left {
            books.set("A", "employment_end = '2026-12-31', status = 'terminated'").await;
        }
        let row = preview(&books, None).await;
        assert!(row.difference.is_zero(), "left: {left}, {:?}", row.difference);
        assert!(row.payment.is_none());
        let all = Corrections::preview(&books.db, 2026, 12, None, None, &[]).await.unwrap();
        assert!(all.is_empty());
    }
}

#[tokio::test]
async fn what_is_shown_is_what_the_next_salary_settles() {
    let books = december("").await;
    let row = preview(&books, Some(chf("7000"))).await;
    let payment = row.payment.unwrap();
    assert_eq!((payment.year, payment.month), (2027, 1));
    // Employment goes on: the rates of 2027.
    assert_eq!(row.difference.ahv_employee, chf("53"));
    assert_eq!(payment.amounts.ahv_employee, chf("60"));
    let paid = row.difference.payout_amount;
    Corrections::confirm(&books.db, 2026, 12, "A", Some(chf("7000")), paid, &[], false, None, "u").await.unwrap();
    let january = books.month(1).await;
    assert_eq!(january.line.payout_amount - january.line.net_salary, payment.amounts.payout_amount);

    // After leaving: the rates of the year earned.
    let books = december("").await;
    books.set("A", "employment_end = '2026-12-31', status = 'terminated'").await;
    let row = preview(&books, Some(chf("7000"))).await;
    assert_eq!(row.payment.unwrap().amounts, row.difference);
}

#[tokio::test]
async fn back_pay_is_taxed_at_the_rate_of_the_month_it_is_paid() {
    let books = december("is_quellensteuer = 1, quellensteuer_rate = 10").await;
    books.set("A", "quellensteuer_rate = 12").await;
    // A new rate alone changes nothing.
    assert!(preview(&books, None).await.difference.is_zero());
    let row = preview(&books, Some(chf("7000"))).await;
    assert_eq!(row.difference.quellensteuer, chf("100"));
    assert_eq!(row.payment.unwrap().amounts.quellensteuer, chf("120"));
    let paid = row.difference.payout_amount;
    Corrections::confirm(&books.db, 2026, 12, "A", Some(chf("7000")), paid, &[], false, None, "u").await.unwrap();
    let january = books.month(1).await;
    assert_eq!(january.details.corrections[0].difference.quellensteuer, chf("120"));
    assert!(january.notices().contains(&"withholding_back_pay"));
    // Paid too much goes back at the rate it was taxed with.
    let books = december("is_quellensteuer = 1, quellensteuer_rate = 10").await;
    books.set("A", "quellensteuer_rate = 12").await;
    let row = preview(&books, Some(chf("5000"))).await;
    assert_eq!(row.payment.unwrap().amounts.quellensteuer, chf("-100"));
}

/// The amounts of TD-072, on books as an update leaves them.
#[tokio::test]
async fn a_run_for_january_2027_uses_the_amounts_of_2027() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "bvg_insured = 1").await;
    let old = books.month_in(2026, 12).await;
    let new = books.month(1).await;
    // 72'000 a year less the coordination deduction.
    assert_eq!(old.details.bvg_salary, chf("45540"));
    assert_eq!(new.details.bvg_salary, chf("45120"));
    assert_eq!(new.details.alv.limit, chf("12350"));
    assert_eq!(new.details.uvg.limit, chf("12350"));

    // Between the two entry thresholds: insured in 2026, not in 2027.
    books.person("B", "1990-05-10", "1900", "bvg_insured = 1").await;
    let (_, lines) = books.calculate_in(2027, 2).await;
    let b = lines.iter().find(|l| l.line.employee_id == "B").unwrap();
    assert_eq!(b.details.bvg_salary, chf("0"));
}
