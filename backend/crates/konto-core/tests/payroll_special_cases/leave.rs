//! Unpaid leave.

use crate::books::{chf, Books, YEAR};
use konto_core::services::employee_leave_service::EmployeeLeaveService;

fn day((month, day): (u32, u32)) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(YEAR, month, day).unwrap()
}

async fn leave(books: &Books, from: (u32, u32), to: (u32, u32), bvg: bool) {
    EmployeeLeaveService::create(&books.db, "A", day(from), day(to), bvg)
        .await
        .expect("leave");
}

fn codes(line: &crate::books::Line) -> Vec<&str> {
    line.details.notices.iter().map(|n| n.code.as_str()).collect()
}

#[tokio::test]
async fn the_salary_is_paid_in_proportion_and_the_employment_goes_on() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    leave(&books, (3, 11), (3, 20), true).await;
    let lines = books.months(2..=3).await;
    let (usual, march) = (&lines[0], &lines[1]);
    // 10 of 30 days are not paid.
    assert_eq!(march.line.gross_salary, chf("4000"));
    assert_eq!(march.details.insured_days, 30);
    assert_eq!(march.line.bvg_employee, usual.line.bvg_employee);
    assert_eq!(march.details.bvg_salary, usual.details.bvg_salary);
    assert!(codes(march).contains(&"leave_accident"));
    assert!(codes(march).contains(&"leave_ahv_minimum"));
    assert!(codes(usual).is_empty(), "{:?}", codes(usual));
}

#[tokio::test]
async fn days_overlap_or_the_wrong_way_round_are_refused() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    leave(&books, (3, 1), (3, 10), true).await;
    for (from, to) in [((3, 10), (3, 12)), ((4, 2), (4, 1))] {
        let again = EmployeeLeaveService::create(&books.db, "A", day(from), day(to), true);
        assert!(again.await.is_err());
    }
}

#[tokio::test]
async fn family_allowances_stop_after_three_more_months_and_the_debt_is_booked() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "has_children = 1, number_of_children = 1, child_allowance_amount = 215").await;
    // January to June without pay, back in July.
    leave(&books, (1, 1), (6, 30), true).await;
    let lines = books.months(1..=7).await;
    let allowances: Vec<_> = lines.iter().map(|l| l.line.child_allowance).collect();
    let paid = chf("215");
    let none = chf("0");
    assert_eq!(allowances, [paid, paid, paid, paid, none, none, paid]);
    // Without a salary the pension fund share is owed by the employee.
    let may = &lines[4];
    assert_eq!(may.line.gross_salary, none);
    assert_eq!(may.line.payout_amount, -may.line.bvg_employee);
    assert!(codes(may).contains(&"employee_owes"));
    assert!(codes(may).contains(&"leave_allowance_stops"));
}

#[tokio::test]
async fn the_pension_fund_can_pause_and_the_13th_salary_counts_what_was_paid() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "annual_salary_13th = 1").await;
    books.rules("thirteenth_payment = 'once', thirteenth_month = 12").await;
    leave(&books, (6, 1), (6, 30), false).await;
    let lines = books.months(1..=12).await;
    assert_eq!(lines[5].line.bvg_employee + lines[5].line.bvg_employer, chf("0"));
    assert_eq!(lines[5].line.payout_amount, chf("0"));
    // A twelfth of eleven months.
    let thirteenth = lines[11].details.thirteenth.as_ref().expect("13th salary").amount;
    assert_eq!(thirteenth, chf("5500"));
}
