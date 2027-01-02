//! What employees owe, and corrections of an earlier year.

use crate::books::{chf, Books, YEAR};
use konto_core::services::employee_leave_service::EmployeeLeaveService;
use konto_core::services::payroll_correction::PayrollCorrectionService as Corrections;
use konto_core::services::payroll_debt;
use konto_core::services::payroll_run_service::PayrollRunService;

#[tokio::test]
async fn a_debt_is_shown_and_set_off_in_part() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    let day = |m, d| chrono::NaiveDate::from_ymd_opt(YEAR, m, d).unwrap();
    EmployeeLeaveService::create(&books.db, "A", day(1, 1), day(1, 31), true).await.unwrap();
    let january = books.month(1).await;
    let owed = -january.line.payout_amount;
    assert!(owed > chf("0"));
    assert_eq!(payroll_debt::outstanding(&books.db).await.unwrap()["A"], owed);

    let (run, lines) = books.calculate(2).await;
    let full = lines[0].line.payout_amount;
    assert!(lines[0].details.notices.iter().any(|n| n.code == "still_owed"));
    // Not more than is owed.
    assert!(PayrollRunService::set_off(&books.db, &run, "A", Some(owed + chf("1"))).await.is_err());
    PayrollRunService::set_off(&books.db, &run, "A", Some(chf("100"))).await.unwrap();
    // Calculating again keeps it.
    let (_, again) = PayrollRunService::calculate(&books.db, &run).await.unwrap();
    assert_eq!(again[0].payout_amount, full - chf("100"));
    PayrollRunService::approve(&books.db, &run, "u").await.unwrap();
    assert_eq!(payroll_debt::outstanding(&books.db).await.unwrap()["A"], owed - chf("100"));
}

#[tokio::test]
async fn back_pay_of_an_earlier_year_counts_in_the_year_it_is_paid() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.month(1).await;
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), Some(chf("7000")), &[]).await.unwrap();
    let paid = rows[0].difference.payout_amount;
    Corrections::confirm(&books.db, YEAR, 1, "A", Some(chf("7000")), paid, &[], false, None, "u").await.unwrap();
    // A year later, with another AHV rate.
    books.sql(&format!(
        "UPDATE payroll_runs SET period_year = {YEAR} - 1 WHERE period_year = {YEAR}"
    )).await;
    books.sql(&format!("UPDATE payroll_corrections SET year = {YEAR} - 1")).await;
    books.rules("ahv_iv_eo_rate_employee = 6, ahv_iv_eo_rate_employer = 6").await;
    let line = books.month(1).await;
    let settled = &line.details.corrections[0].difference;
    assert_eq!(settled.ahv_employee, chf("60"));
    assert_eq!(line.line.ahv_employee, chf("360"));
    assert_eq!(line.line.payout_amount, line.line.net_salary + settled.payout_amount);
}

#[tokio::test]
async fn paid_back_by_bank_it_is_not_owed_any_more() {
    use konto_core::services::payroll_debt::outstanding;
    use konto_core::services::payroll_debt_repayment::repay;

    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.month(1).await;
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), Some(chf("1000")), &[]).await.unwrap();
    let back = rows[0].difference.payout_amount;
    Corrections::confirm(&books.db, YEAR, 1, "A", Some(chf("1000")), back, &[], false, None, "u").await.unwrap();
    books.set("A", "employment_end = '2027-01-31'").await;
    books.month(2).await;
    let owed = outstanding(&books.db).await.unwrap()["A"];
    assert_eq!(owed, -back);

    let day = chrono::NaiveDate::from_ymd_opt(YEAR, 3, 5).unwrap();
    assert!(repay(&books.db, "A", day, "acct-1020", owed + chf("1"), "user").await.is_err());
    assert!(repay(&books.db, "A", day, "acct-5000", chf("100"), "user").await.is_err());
    repay(&books.db, "A", day, "acct-1020", chf("100"), "user").await.unwrap();
    assert_eq!(outstanding(&books.db).await.unwrap()["A"], owed - chf("100"));
    let paid = repay(&books.db, "A", day, "acct-1020", owed - chf("100"), "user").await.unwrap();
    assert!(outstanding(&books.db).await.unwrap().is_empty());
    // A reversed booking brings the debt back.
    konto_core::services::journal_service::JournalService::reverse_entry(&books.db, &paid.journal_entry_id, "user")
        .await
        .unwrap();
    assert_eq!(outstanding(&books.db).await.unwrap()["A"], owed - chf("100"));
}
