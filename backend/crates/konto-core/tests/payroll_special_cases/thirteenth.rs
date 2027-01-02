use konto_core::services::lohnausweis_service::LohnausweisService;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::payroll_thirteenth::Fixed;
use konto_core::services::payroll_settings_service::PayrollSettingsService;
use konto_core::services::pdf_payslip::PdfPayslipService;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

use crate::books::{chf, sum, Books, Line, YEAR};

#[tokio::test]
async fn the_13th_salary_in_december_uses_what_is_left_of_the_ceiling() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "12000", "annual_salary_13th = 1").await;
    let lines = books.months(1..=12).await;
    assert!(lines[..11].iter().all(|l| l.line.gross_salary == chf("12000") && l.line.alv_employee == chf("132")));
    let december = &lines[11];
    assert_eq!((december.thirteenth(), december.line.gross_salary), (chf("12000"), chf("24000")));
    assert_eq!(december.details.alv.basis, chf("16200")); // 148'200 less 11 x 12'000
    assert_eq!(december.line.alv_employee, chf("178.2"));
    assert_eq!(december.line.ahv_employee, chf("1272")); // 5.3 % of 24'000
    assert_eq!(december.line.ktg_employee, chf("120"));
    // The pension fund insures the yearly salary, the same every month.
    assert!(lines.iter().all(|l| l.line.bvg_employee == december.line.bvg_employee));
    assert!(december.notices().is_empty(), "{:?}", december.notices());

    let certificate = LohnausweisService::get_for_employee(&books.db, YEAR, "A").await.unwrap();
    assert_eq!((certificate.total_gross, certificate.total_thirteenth), (chf("156000"), chf("12000")));
    let booked = "SELECT CAST(debit_amount AS TEXT) FROM journal_lines WHERE account_id = 'acct-5000' \
                  ORDER BY debit_amount DESC";
    let booked = books.db.query_one(Statement::from_string(DbBackend::Sqlite, booked)).await.unwrap().unwrap();
    assert_eq!(chf(&booked.try_get_by_index::<String>(0).unwrap()), chf("24000"));

    let runs = PayrollRunService::list(&books.db).await.unwrap();
    let run = runs.iter().find(|r| r.period_month == 12).unwrap();
    let slip = PdfPayslipService::source(&books.db, &run.id, "A").await.unwrap();
    assert!(slip.contains("13. Monatslohn: 1/12 von CHF 144'000.00 (Januar bis Dezember)"), "{slip}");
    assert!(slip.contains("ALV (1.1%) auf CHF 16'200.00"), "{slip}");
    PdfPayslipService::generate(&books.db, &run.id, "A").await.unwrap();
}

#[tokio::test]
async fn the_13th_salary_counts_for_the_pension_fund() {
    let books = Books::new().await;
    // 12 x 1'800 is below the threshold of 23'040, 13 x 1'800 is above.
    books.person("A", "1980-01-01", "1800", "").await;
    assert_eq!(books.month(1).await.line.bvg_employee, Decimal::ZERO);
    books.set("A", "annual_salary_13th = 1").await;
    assert_eq!(books.month(2).await.details.bvg_salary, chf("3840"));
}

#[tokio::test]
async fn half_years_and_months_add_up_to_one_salary() {
    for (payment, when) in [("halves", vec![6, 12]), ("monthly", (1..=12).collect())] {
        let books = Books::new().await;
        books.rules(&format!("thirteenth_payment = '{payment}'")).await;
        books.person("A", "1980-01-01", "7000", "annual_salary_13th = 1").await;
        let lines = books.months(1..=12).await;
        let paid: Vec<i32> =
            (1..=12).zip(&lines).filter(|(_, l)| !l.thirteenth().is_zero()).map(|(m, _)| m).collect();
        assert_eq!(paid, when, "{payment}");
        assert_eq!(sum(&lines, Line::thirteenth), chf("7000"), "{payment}");
        assert_eq!(sum(&lines, |l| l.details.alv.basis), chf("91000"), "{payment}");
    }
}

#[tokio::test]
async fn joining_and_leaving_pays_a_part_of_the_13th_salary() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000",
        "annual_salary_13th = 1, employment_start = '2027-03-16', employment_end = '2027-08-10'").await;
    let lines = books.months(3..=8).await;
    let last = &lines[5];
    // 15 + 4 x 30 + 10 = 145 of 360 days
    assert_eq!(last.thirteenth(), chf("2416.67"));
    assert_eq!(last.line.gross_salary, chf("4416.67"));
    assert_eq!(sum(&lines, Line::thirteenth), chf("2416.67"));
}

#[tokio::test]
async fn paying_in_november_covers_december_and_corrects_it_later() {
    let books = Books::new().await;
    books.rules("thirteenth_month = 11").await;
    books.person("A", "1980-01-01", "6000", "annual_salary_13th = 1").await;
    let lines = books.months(1..=11).await;
    assert_eq!(lines[10].thirteenth(), chf("6000"));
    books.set("A", "gross_monthly_salary = 7200").await;
    let (run, december) = books.calculate(12).await;
    assert_eq!(december[0].thirteenth(), chf("100"));
    // Leaves earlier than expected: Konto tells, but takes nothing back by itself.
    books.set("A", "gross_monthly_salary = 6000, employment_end = '2027-12-15'").await;
    let (_, lines) = PayrollRunService::calculate(&books.db, &run).await.unwrap();
    let line = Line::new(lines.into_iter().next().unwrap());
    assert_eq!((line.thirteenth(), line.line.gross_salary), (Decimal::ZERO, chf("3000")));
    let notice = line.details.notices.iter().find(|n| n.code == "thirteenth_overpaid").unwrap();
    assert_eq!(notice.amount, Some(chf("250")));
}

#[tokio::test]
async fn nothing_is_paid_until_the_company_has_decided() {
    let books = Books::new().await;
    books.rules("thirteenth_payment = NULL").await;
    books.person("A", "1980-01-01", "6000", "annual_salary_13th = 1").await;
    books.months(1..=11).await;
    let (run, lines) = books.calculate(12).await;
    assert_eq!((lines[0].thirteenth(), lines[0].notices()), (Decimal::ZERO, vec!["thirteenth_undecided"]));

    // By hand it can be paid all the same, and stays when calculated again.
    let set = |amount: Option<rust_decimal::Decimal>| {
        let by_hand = amount.map(|amount| Fixed { amount, previous_year: false });
        PayrollRunService::set_thirteenth(&books.db, &run, "A", by_hand)
    };
    set(Some(chf("1500"))).await.unwrap();
    let (_, lines) = PayrollRunService::calculate(&books.db, &run).await.unwrap();
    assert_eq!(lines[0].gross_salary, chf("7500"));
    books.rules("thirteenth_payment = 'once'").await;
    let (_, lines) = set(None).await.unwrap();
    assert_eq!(lines[0].gross_salary, chf("12000"));
    let (_, lines) = set(Some(Decimal::ZERO)).await.unwrap();
    assert_eq!(lines[0].gross_salary, chf("6000"));
    assert!(set(Some(chf("-1"))).await.is_err());
}

#[tokio::test]
async fn an_update_pays_nobody_a_13th_salary_by_itself() {
    let before = Migrator::migrations().iter().position(|m| m.name().contains("payroll_special_cases")).unwrap();
    for (switch, payment) in [(0, Some("once")), (1, None)] {
        let mut opts = ConnectOptions::new("sqlite::memory:");
        opts.max_connections(1);
        let db = Database::connect(opts).await.unwrap();
        Migrator::up(&db, Some(u32::try_from(before).unwrap())).await.unwrap();
        db.execute_unprepared(&format!(
            "INSERT INTO employees (id, first_name, last_name, ahv_number, date_of_birth, street, postal_code, city, \
             country, iban, employment_start, gross_monthly_salary, annual_salary_13th, created_at, updated_at) \
             VALUES ('A', 'E', 'M', '756', '1980-01-01', 'S', '3000', 'B', 'CH', 'CH', '2020-01-01', 6000, {switch}, \
             '2026-01-01 00:00:00', '2026-01-01 00:00:00')"
        ))
        .await
        .unwrap();
        Migrator::up(&db, None).await.unwrap();
        for set in PayrollSettingsService::list(&db).await.unwrap() {
            assert_eq!(set.thirteenth_payment.as_deref(), payment, "{}", set.year);
            assert_eq!(set.ahv_allowance_year, chf("16800"));
        }
    }
}

#[tokio::test]
async fn months_paid_elsewhere_count_for_the_13th_salary() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000", "annual_salary_13th = 1").await;
    books.months(7..=11).await;
    let december = books.month(12).await;
    assert_eq!(december.thirteenth(), chf("6000"));
    let notice = &december.details.notices[0];
    assert_eq!((notice.code.as_str(), notice.months.clone()), ("earlier_months_missing", (1..=6).collect()));
}

#[tokio::test]
async fn months_paid_elsewhere_count_for_the_ceilings() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "12000", "annual_salary_13th = 1").await;
    let december = books.month(12).await;
    assert_eq!(december.line.gross_salary, chf("24000"));
    assert_eq!(december.details.alv.basis, chf("16200")); // as with eleven runs in Konto
    assert_eq!(december.details.uvg.basis, chf("16200"));
    assert_eq!(december.notices(), ["earlier_months_missing"]);
}
