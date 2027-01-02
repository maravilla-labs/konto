//! Payroll rates per year and contribution rules against a migrated database.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::services::payroll_calculation::{calculate_payroll_line, PayrollLineCalc};
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::payroll_settings_service::PayrollSettingsService;
use konto_core::services::payroll_year::YearSoFar;
use konto_db::entities::employee;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn cents(v: i64) -> Decimal {
    Decimal::new(v, 2)
}

async fn setup() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db
}

fn person(id: &str, born: NaiveDate, monthly: i64) -> employee::Model {
    let now = date(2026, 1, 1).and_hms_opt(0, 0, 0).unwrap();
    employee::Model {
        id: id.into(),
        number: None,
        user_id: None,
        first_name: "Erika".into(),
        last_name: id.into(),
        email: None,
        phone: None,
        ahv_number: "756.1234.5678.97".into(),
        date_of_birth: born,
        sex: None,
        language: None,
        nationality: "CH".into(),
        street: "Musterweg 1".into(),
        postal_code: "3000".into(),
        city: "Bern".into(),
        country: "CH".into(),
        iban: "CH9300762011623852957".into(),
        bic: None,
        bank_name: None,
        employment_start: date(2020, 1, 1),
        employment_end: None,
        position: None,
        department: None,
        employment_percentage: Decimal::from(100),
        gross_monthly_salary: Decimal::from(monthly),
        annual_salary_13th: false,
        has_children: false,
        number_of_children: 0,
        child_allowance_amount: Decimal::ZERO,
        education_allowance_amount: Decimal::ZERO,
        ahv_allowance_waived: false,
        bvg_insured: true,
        bvg_after_reference_rate: None,
        uvg_insured: true,
        ktg_insured: true,
        is_quellensteuer: false,
        quellensteuer_tariff: None,
        quellensteuer_rate: None,
        marital_status: "single".into(),
        canton: "BE".into(),
        status: "active".into(),
        notes: None,
        created_at: now,
        updated_at: now,
    }
}

async fn line(db: &DatabaseConnection, e: &employee::Model, on: NaiveDate) -> PayrollLineCalc {
    let year = chrono::Datelike::year(&on);
    let set = PayrollSettingsService::for_year(db, year).await.unwrap();
    calculate_payroll_line(e, &set, on, &YearSoFar::default(), None)
}

#[tokio::test]
async fn a_run_uses_the_rates_of_its_own_year() {
    let db = setup().await;
    let e = person("Muster", date(1988, 6, 1), 6000);
    e.into_active_model().reset_all().insert(&db).await.unwrap();

    // (72000 - deduction) * (10 % savings + 2.5 % risk) / 12, half each
    for (year, bvg) in [(2026, 23719), (2027, 23500)] {
        let run = PayrollRunService::create(&db, 1, year).await.unwrap();
        for _ in 0..2 {
            let (_, lines) = PayrollRunService::calculate(&db, &run.id).await.unwrap();
            assert_eq!(lines[0].bvg_employee, cents(bvg), "{year}");
            assert_eq!(lines[0].ahv_employee, cents(31800));
        }
    }
}

#[tokio::test]
async fn a_missing_year_is_refused_until_it_is_added() {
    let db = setup().await;
    let error = PayrollRunService::create(&db, 1, 2028).await.unwrap_err().to_string();
    assert!(error.contains("2028"), "{error}");

    let set = PayrollSettingsService::create_year(&db, 2028).await.unwrap();
    assert_eq!(set.bvg_entry_threshold, Decimal::from(23040));
    assert!(PayrollSettingsService::create_year(&db, 2028).await.is_err());
    PayrollRunService::create(&db, 1, 2028).await.unwrap();
}

#[tokio::test]
async fn bvg_follows_the_calendar_year_and_the_threshold() {
    let db = setup().await;
    // Turns 35 in December: 10 % savings from January.
    let e = person("a", date(1992, 12, 31), 6000);
    let l = line(&db, &e, date(2027, 1, 25)).await;
    assert_eq!(l.bvg_employee + l.bvg_employer, cents(47000));
    // Risk only up to the year of the 24th birthday, nothing below 18.
    let l = line(&db, &person("b", date(2003, 1, 1), 6000), date(2027, 1, 25)).await;
    assert_eq!(l.bvg_employee + l.bvg_employer, cents(9400));
    let l = line(&db, &person("c", date(2010, 1, 1), 2500), date(2027, 1, 25)).await;
    assert_eq!((l.bvg_employee, l.ahv_employee, l.alv_employee), (cents(0), cents(0), cents(0)));
    assert!(l.nbu_employee > Decimal::ZERO);
    // Exactly 23'040 a year is not yet above the threshold.
    let l = line(&db, &person("d", date(1980, 1, 1), 1920), date(2027, 1, 25)).await;
    assert_eq!(l.bvg_employee, cents(0));
    let l = line(&db, &person("d", date(1980, 1, 1), 1921), date(2027, 1, 25)).await;
    assert_eq!(l.bvg_employee + l.bvg_employer, cents(5600)); // 3840 * 17.5 % / 12
}

#[tokio::test]
async fn contributions_stop_after_the_month_of_the_65th_birthday() {
    let db = setup().await;
    let e = person("a", date(1962, 3, 10), 6000);
    let march = line(&db, &e, date(2027, 3, 25)).await;
    assert!(march.bvg_employee > Decimal::ZERO && march.alv_employee > Decimal::ZERO);
    let april = line(&db, &e, date(2027, 4, 25)).await;
    assert_eq!((april.bvg_employee, april.alv_employee), (cents(0), cents(0)));
}

#[tokio::test]
async fn caps_are_monthly_and_insurance_switches_count() {
    let db = setup().await;
    let mut e = person("a", date(1980, 1, 1), 20000);
    let l = line(&db, &e, date(2027, 1, 25)).await;
    assert_eq!(l.alv_employee, cents(13585)); // 12350 * 1.1 %
    assert_eq!(l.nbu_employee, cents(18525)); // 12350 * 1.5 %
    assert_eq!(l.ahv_employee, cents(106_000)); // no cap
    assert_eq!(l.bvg_employee + l.bvg_employer, cents(95200)); // 65280 * 17.5 % / 12

    e.bvg_insured = false;
    e.uvg_insured = false;
    e.ktg_insured = false;
    let l = line(&db, &e, date(2027, 1, 25)).await;
    assert_eq!(l.bvg_employee + l.nbu_employee + l.bu_employer + l.ktg_employee, cents(0));
}

#[tokio::test]
async fn only_people_employed_in_the_month_are_paid() {
    let db = setup().await;
    let born = date(1988, 6, 1);
    let mut joins = person("Joins", born, 6000);
    joins.employment_start = date(2027, 3, 1);
    let mut left = person("Left", born, 6000);
    left.employment_end = Some(date(2027, 2, 28));
    left.status = "terminated".into();
    let mut forgotten = person("Forgotten", born, 6000); // left, but still set to active
    forgotten.employment_end = Some(date(2026, 12, 31));
    for e in [joins, left, forgotten] {
        e.into_active_model().reset_all().insert(&db).await.unwrap();
    }

    for (month, who) in [(2, "Left"), (3, "Joins")] {
        let run = PayrollRunService::create(&db, month, 2027).await.unwrap();
        let (_, lines) = PayrollRunService::calculate(&db, &run.id).await.unwrap();
        let ids: Vec<_> = lines.iter().map(|l| l.employee_id.as_str()).collect();
        assert_eq!(ids, [who]);
    }
}
