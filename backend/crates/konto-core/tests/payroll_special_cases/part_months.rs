use konto_core::services::payroll_days::month_part;
use konto_core::services::payroll_run_service::PayrollRunService;
use rust_decimal::Decimal;

use crate::books::{chf, date, sum, Books};

#[test]
fn days_count_like_the_insurances_do() {
    // Examples of Kreisschreiben 45 of the ESTV, 6.6
    let joins = |day: &str| {
        let start = date(day);
        let first = date(&format!("{}-01", &day[..7]));
        month_part(first, start, None, "days_30").unwrap().insured
    };
    let leaves = |day: &str| {
        let first = date(&format!("{}-01", &day[..7]));
        month_part(first, date("2020-01-01"), Some(date(day)), "days_30").unwrap().insured
    };
    for (day, days) in [
        ("2023-03-31", 1), ("2023-03-30", 1), ("2023-03-29", 2), ("2024-02-29", 1), ("2024-02-28", 1),
        ("2023-02-28", 1), ("2023-02-27", 4),
    ] {
        assert_eq!(joins(day), days, "joins {day}");
    }
    for (day, days) in [
        ("2023-03-31", 30), ("2023-03-30", 30), ("2023-03-29", 29), ("2024-02-29", 30), ("2024-02-28", 30),
        ("2023-02-28", 30), ("2023-02-27", 27),
    ] {
        assert_eq!(leaves(day), days, "leaves {day}");
    }
    let within = month_part(date("2027-04-01"), date("2027-04-10"), Some(date("2027-04-12")), "days_30");
    assert_eq!(within.unwrap().insured, 3);
    assert_eq!(month_part(date("2027-04-01"), date("2027-05-01"), None, "days_30"), None);
}

#[tokio::test]
async fn joining_on_the_16th_pays_half_a_month() {
    let books = Books::new().await;
    books.person("Joins", "1988-06-01", "6000",
        "employment_start = '2027-08-16', has_children = 1, number_of_children = 1, child_allowance_amount = 215").await;
    for (method, salary, days) in
        [("days_30", "3000", (15, 30)), ("calendar_days", "3096.77", (16, 31)), ("working_days", "3272.73", (12, 22))]
    {
        books.rules(&format!("part_month_method = '{method}'")).await;
        let (run, lines) = books.calculate(8).await;
        let l = &lines[0];
        assert_eq!(l.line.gross_salary, chf(salary), "{method}");
        assert_eq!((l.details.paid_days, l.details.month_days, l.details.insured_days), (days.0, days.1, 15));
        // The pension fund and the child allowance count 30 days whatever the method.
        assert_eq!(l.line.bvg_employee + l.line.bvg_employer, chf("235")); // half of 470.00
        assert_eq!(l.line.child_allowance, chf("107.5"));
        PayrollRunService::delete(&books.db, &run).await.unwrap();
    }
    books.rules("part_month_method = 'days_30', bvg_part_month = 'larger_part'").await;
    let (run, lines) = books.calculate(8).await;
    assert_eq!(lines[0].line.bvg_employee, Decimal::ZERO); // 15 days are not more than half
    PayrollRunService::delete(&books.db, &run).await.unwrap();
    books.set("Joins", "employment_start = '2027-08-15'").await;
    let (_, lines) = books.calculate(8).await;
    assert_eq!(lines[0].line.bvg_employee, chf("235")); // 16 days: the whole month
}

#[tokio::test]
async fn ceilings_follow_the_days_of_employment() {
    // Leaflet 2.08, no. 4: 15 April to 29 December are 255 days, 104'975 of 116'200.
    let books = Books::new().await;
    books.person("High", "1980-01-01", "13670.5882",
        "employment_start = '2027-04-15', employment_end = '2027-12-29'").await;
    let lines = books.months(4..=12).await;
    assert_eq!(lines.iter().map(|l| l.details.alv.days).sum::<i32>(), 255);
    assert_eq!(sum(&lines, |l| l.line.gross_salary).round(), chf("116200"));
    assert_eq!(sum(&lines, |l| l.details.alv.basis), chf("104975"));
    assert_eq!(sum(&lines, |l| l.details.uvg.basis), chf("104975"));
    // 1.1 % of 104'975, give or take a rounding per month
    assert!((sum(&lines, |l| l.line.alv_employee) - chf("1154.73")).abs() <= chf("0.05"));
    // No ceiling for AHV
    assert_eq!(sum(&lines, |l| l.details.ahv_basis), sum(&lines, |l| l.line.gross_salary));
}
