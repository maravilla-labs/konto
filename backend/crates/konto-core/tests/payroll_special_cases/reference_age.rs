use konto_core::services::payroll_days::past_reference_age;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::pdf_payslip::PdfPayslipService;
use rust_decimal::Decimal;

use crate::books::{chf, date, sum, Books, Line};

#[test]
fn the_reference_age_of_women_rises_in_steps() {
    // Born on 15 February: from which month is somebody past the reference age?
    for (year, sex, from) in [
        (1960, "female", "2024-03-01"), (1961, "female", "2025-06-01"), (1962, "female", "2026-09-01"),
        (1963, "female", "2027-12-01"), (1964, "female", "2029-03-01"), (1963, "male", "2028-03-01"),
    ] {
        let born = date(&format!("{year}-02-15"));
        assert!(past_reference_age(born, Some(sex), date(from)), "{year} {sex}");
        assert!(!past_reference_age(born, Some(sex), date(from).pred_opt().unwrap()), "{year} {sex}");
    }
}

#[tokio::test]
async fn the_allowance_starts_after_the_month_of_the_reference_age() {
    let books = Books::new().await;
    books.person("A", "1962-03-10", "5000", "annual_salary_13th = 1").await;
    let lines = books.months(1..=12).await;
    let march = &lines[2];
    assert_eq!((march.details.ahv_basis, march.line.alv_employee), (chf("5000"), chf("55")));
    let april = &lines[3];
    assert_eq!(april.details.ahv_basis, chf("3600"));
    assert_eq!(april.line.ahv_employee, chf("190.8"));
    assert_eq!((april.line.alv_employee, april.line.bvg_employee), (Decimal::ZERO, Decimal::ZERO));
    assert_eq!(april.line.nbu_employee, chf("75")); // accident insurance has no allowance
    assert_eq!(april.line.fak_employer, chf("57.6")); // 1.6 % of 3'600
    // A quarter of the 13th salary was earned before: ALV and no allowance on it.
    let december = &lines[11];
    assert_eq!(december.details.thirteenth.as_ref().unwrap().before_reference_age, chf("1250"));
    assert_eq!(december.details.alv.basis, chf("1250"));
    assert_eq!(december.details.ahv_basis, chf("8600")); // 10'000 - 1'400
    // 9 months x 1'400 in the year
    assert_eq!(sum(&lines, |l| l.line.gross_salary - l.details.ahv_basis), chf("12600"));
}

#[tokio::test]
async fn the_allowance_counts_for_the_year() {
    // Leaflet 2.01, no. 18, example 2: 9'200 less 2 x 1'400 leaves 6'400.
    let books = Books::new().await;
    books.person("A", "1961-01-01", "8000", "employment_start = '2027-03-01', employment_end = '2027-04-06'").await;
    let march = books.month(3).await;
    assert_eq!(march.details.ahv_basis, chf("6600"));
    books.set("A", "gross_monthly_salary = 6000").await; // 6 of 30 days make 1'200
    let april = books.month(4).await;
    assert_eq!(april.line.gross_salary, chf("1200"));
    assert_eq!(march.details.ahv_basis + april.details.ahv_basis, chf("6400"));
    assert_eq!(april.line.ahv_employee, chf("-10.6")); // 200 too much in March
    let slip = PdfPayslipService::source(&books.db, &april.line.payroll_run_id, "A").await.unwrap();
    assert!(slip.contains("[\\+ 10.60]"), "{slip}");
    assert!(slip.contains("Monatslohn: 6 von 30 Tagen, voller Monat CHF 6'000.00"), "{slip}");

    // A small salary uses the rest of the allowance with the 13th salary.
    let books = Books::new().await;
    books.person("B", "1960-01-01", "1300", "annual_salary_13th = 1").await;
    let lines = books.months(1..=12).await;
    assert_eq!(sum(&lines, |l| l.details.ahv_basis), chf("100")); // 16'900 - 16'800
}

#[tokio::test]
async fn who_waives_the_allowance_does_so_for_the_whole_year() {
    let books = Books::new().await;
    books.person("A", "1961-01-01", "5000", "ahv_allowance_waived = 1").await;
    let january = books.month(1).await;
    assert_eq!(january.line.ahv_employee, chf("265"));
    assert_eq!(january.line.alv_employee, Decimal::ZERO);
    books.set("A", "ahv_allowance_waived = 0").await;
    let february = books.month(2).await;
    assert_eq!(february.line.ahv_employee, chf("265"));
    assert_eq!(february.notices(), ["waiver_next_year"]);
}

#[tokio::test]
async fn earlier_payslips_without_the_allowance_stay_as_they_are() {
    let books = Books::new().await;
    books.person("A", "1961-01-01", "5000", "").await;
    books.month(1).await;
    // As calculated before Konto knew the allowance
    books.sql("UPDATE payroll_run_lines SET details = NULL, ahv_employee = 265, ahv_employer = 265").await;
    let february = books.month(2).await;
    assert_eq!(february.details.ahv_basis, chf("3600"));
    assert_eq!(february.notices(), ["allowance_from_now"]);
}

#[tokio::test]
async fn women_born_1961_to_1963_need_their_sex_recorded() {
    let books = Books::new().await;
    books.person("A", "1963-01-20", "5000", "").await; // 64 and 9 months in October 2027
    books.months(1..=10).await;
    let (run, lines) = books.calculate(11).await;
    assert_eq!((lines[0].details.ahv_basis, lines[0].notices()), (chf("5000"), vec!["sex_missing"]));
    books.set("A", "sex = 'female'").await;
    let (_, lines) = PayrollRunService::calculate(&books.db, &run).await.unwrap();
    let line = Line::new(lines.into_iter().next().unwrap());
    assert_eq!((line.details.ahv_basis, line.notices().len()), (chf("3600"), 0));
}
