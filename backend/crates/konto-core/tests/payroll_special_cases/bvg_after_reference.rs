//! The pension fund after the reference age (BVG Art. 33b).

use crate::books::{chf, Books, Line};

/// Born in May: reaches 65 in May and 70 five years later, both seen from 2027.
async fn pension_fund(born: &str, more: &str) -> (Line, Line) {
    let books = Books::new().await;
    books.person("A", born, "6000", more).await;
    let mut lines = books.months(5..=6).await;
    let june = lines.remove(1);
    (lines.remove(0), june)
}

#[tokio::test]
async fn it_ends_with_the_reference_age_unless_a_rate_is_given() {
    let (may, june) = pension_fund("1962-05-10", "").await;
    assert!(may.line.bvg_employee > chf("0"));
    assert_eq!(june.line.bvg_employee + june.line.bvg_employer, chf("0"));

    let (may, june) = pension_fund("1962-05-10", "bvg_after_reference_rate = 10").await;
    // The month of the reference age still has the rate of the age.
    assert_ne!(may.details.bvg_rate, chf("10"));
    assert_eq!(june.details.bvg_rate, chf("10"));
    // Same insured salary as before: 72'000 less the coordination deduction.
    assert_eq!(june.details.bvg_salary, may.details.bvg_salary);
    let month = (june.details.bvg_salary * chf("10") / chf("1200")).round_dp(2);
    assert_eq!(june.line.bvg_employee + june.line.bvg_employer, month);
}

#[tokio::test]
async fn it_ends_with_the_month_of_the_70th_birthday() {
    let (may, june) = pension_fund("1957-05-10", "bvg_after_reference_rate = 10").await;
    assert!(may.line.bvg_employee > chf("0"));
    assert_eq!(june.line.bvg_employee + june.line.bvg_employer, chf("0"));
}
