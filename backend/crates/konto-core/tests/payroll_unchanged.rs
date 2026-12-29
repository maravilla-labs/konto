//! Payroll of ordinary months must not change. The snapshot holds the results of
//! the calculation before part months, the 13th salary and the allowance after the
//! reference age were added. The people are inserted with the columns of that time.
//!
//! `UPDATE_PAYROLL_SNAPSHOT=1` writes the file anew. Do so only when ordinary
//! payslips are meant to change.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write;

use konto_core::services::lohnausweis_service::LohnausweisService;
use konto_core::services::payout_service::PayoutService;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::pdf_payslip::PdfPayslipService;
use konto_core::services::settings_service::SettingsService;
use konto_migration::Migrator;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/payroll_unchanged.txt");
const LAST_MIGRATION: &str = "m20240101_000105_api_keys";
const COLUMNS: &str = "gross_salary, ahv_employee, ahv_employer, alv_employee, alv_employer, bvg_employee, \
    bvg_employer, nbu_employee, bu_employer, ktg_employee, ktg_employer, fak_employer, quellensteuer, \
    child_allowance, net_salary, payout_amount, total_employer_cost";

async fn sql(db: &DatabaseConnection, statement: &str) {
    db.execute_unprepared(statement).await.unwrap_or_else(|e| panic!("{statement}\n{e}"));
}

/// Each row as one line of figures with two decimals.
async fn rows(db: &DatabaseConnection, name: &str, columns: &str, rest: &str) -> String {
    let figures: Vec<String> =
        columns.split(',').map(|c| format!("printf('%.2f', {})", c.trim())).collect();
    let query = format!("SELECT {name} || ': ' || {} FROM {rest}", figures.join(" || ' ' || "));
    let found = db.query_all(Statement::from_string(DbBackend::Sqlite, query)).await.unwrap();
    found.iter().map(|r| r.try_get_by_index::<String>(0).unwrap() + "\n").collect()
}

struct Person {
    name: &'static str,
    born: &'static str,
    salary: &'static str,
    percentage: &'static str,
    /// Further columns with their values.
    more: &'static [(&'static str, &'static str)],
}

const fn person(name: &'static str, born: &'static str, salary: &'static str) -> Person {
    Person { name, born, salary, percentage: "100", more: &[] }
}

const PEOPLE: [Person; 13] = [
    person("Average", "1988-06-01", "6000"),
    person("High", "1980-01-01", "20000"),
    person("AtTheLimit", "1971-05-05", "12350"),
    person("Minor", "2010-01-01", "2500"),
    person("Young", "2003-02-01", "4321.55"),
    person("BelowPension", "1980-01-01", "1890"),
    Person { percentage: "60", ..person("PartTime", "1975-09-09", "7333.35") },
    Person {
        more: &[("is_quellensteuer", "1"), ("quellensteuer_rate", "8.37"), ("has_children", "1"),
            ("number_of_children", "2"), ("child_allowance_amount", "230")],
        ..person("TaxedAtSource", "1990-03-03", "7100")
    },
    Person {
        more: &[("bvg_insured", "0"), ("uvg_insured", "0"), ("ktg_insured", "0")],
        ..person("Uninsured", "1985-01-01", "5000")
    },
    // The switch was there but did nothing. It must not start to pay by itself.
    Person { more: &[("annual_salary_13th", "1")], ..person("Thirteenth", "1983-04-04", "8000") },
    // Whole months, so nothing is in proportion.
    Person { more: &[("employment_end", "'2027-03-31'")], ..person("LeavesAtMonthEnd", "1982-01-01", "13000") },
    Person { more: &[("employment_start", "'2027-02-01'")], ..person("JoinsOnTheFirst", "1992-12-31", "5500") },
    // Reaches 65 in March 2027, which is still an ordinary month.
    Person { more: &[("employment_end", "'2027-03-31'")], ..person("Turns65", "1962-03-10", "6000") },
];

async fn setup() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    let before = Migrator::migrations().iter().position(|m| m.name() == LAST_MIGRATION).unwrap() + 1;
    Migrator::up(&db, Some(u32::try_from(before).unwrap())).await.unwrap();
    for p in &PEOPLE {
        let mut all = vec![
            ("id", format!("'{}'", p.name)), ("first_name", "'Erika'".into()),
            ("last_name", format!("'{}'", p.name)), ("ahv_number", "'756.1234.5678.97'".into()),
            ("date_of_birth", format!("'{}'", p.born)), ("street", "'Musterweg 1'".into()),
            ("postal_code", "'3000'".into()), ("city", "'Bern'".into()), ("country", "'CH'".into()),
            ("iban", "'CH9300762011623852957'".into()), ("employment_start", "'2020-01-01'".into()),
            ("employment_percentage", p.percentage.into()), ("gross_monthly_salary", p.salary.into()),
            ("status", "'active'".into()), ("created_at", "'2026-01-01 00:00:00'".into()),
            ("updated_at", "'2026-01-01 00:00:00'".into()),
        ];
        for (column, value) in p.more {
            all.retain(|(c, _)| c != column);
            all.push((column, (*value).to_string()));
        }
        let (columns, values): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        sql(&db, &format!("INSERT INTO employees ({}) VALUES ({})", columns.join(", "), values.join(", "))).await;
    }
    Migrator::up(&db, None).await.unwrap();
    sql(&db, "INSERT INTO users (id, email, password_hash, full_name, role_id, is_active, language, created_at, updated_at) \
         VALUES ('user', 'user@example.com', '-', 'Erika Muster', 'role-admin', 1, 'de', '2026-01-01 00:00:00', \
         '2026-01-01 00:00:00')").await;
    sql(&db, "DELETE FROM fiscal_years").await;
    // The standard chart has no account for withholding tax yet.
    sql(&db, "INSERT OR IGNORE INTO accounts (id, number, name, account_type, is_active, created_at, updated_at) \
              SELECT 'acct-2279', 2279, 'KK Quellensteuer', account_type, 1, created_at, updated_at \
              FROM accounts WHERE id = 'acct-2274'").await;
    let mut company: konto_db::entities::company_setting::ActiveModel =
        SettingsService::get_or_create(&db).await.unwrap().into();
    company.legal_name = Set("Muster GmbH".into());
    company.update(&db).await.unwrap();
    db
}

async fn results() -> String {
    let db = setup().await;
    let mut out = String::new();
    for (month, year) in [(12, 2026), (1, 2027), (2, 2027), (3, 2027), (4, 2027), (12, 2027)] {
        if (month, year) == (4, 2027) {
            // A raise in the course of the year.
            sql(&db, "UPDATE employees SET gross_monthly_salary = 14000 WHERE id = 'AtTheLimit'").await;
        }
        let run = PayrollRunService::create(&db, month, year).await.unwrap();
        PayrollRunService::calculate(&db, &run.id).await.unwrap();
        PayrollRunService::approve(&db, &run.id, "user").await.unwrap();
        PayoutService::generate_payouts(&db, &run.id).await.unwrap();
        let of_run = format!("payroll_run_id = '{}' ORDER BY employee_id", run.id);
        writeln!(out, "== {month}/{year}").unwrap();
        out += &rows(&db, "employee_id", COLUMNS, &format!("payroll_run_lines WHERE {of_run}")).await;
        let totals = "total_gross, total_net, total_employer_cost";
        out += &rows(&db, "'Run'", totals, &format!("payroll_runs WHERE id = '{}'", run.id)).await;
        let booked = format!(
            "journal_lines WHERE journal_entry_id = (SELECT journal_entry_id FROM payroll_runs WHERE id = '{}') \
             ORDER BY description", run.id);
        out += &rows(&db, "'Booked ' || description", "debit_amount, credit_amount", &booked).await;
        out += &rows(&db, "'Paid ' || employee_id", "amount", &format!("payout_entries WHERE {of_run}")).await;
        if year == 2027 && month == 3 {
            for who in ["Average", "TaxedAtSource", "Turns65"] {
                writeln!(out, "-- Payslip {who}").unwrap();
                out += &PdfPayslipService::source(&db, &run.id, who).await.unwrap();
            }
        }
    }
    let mut certificates = LohnausweisService::list_for_year(&db, 2027).await.unwrap();
    certificates.sort_by(|a, b| a.employee.id.cmp(&b.employee.id));
    for c in certificates {
        writeln!(
            out, "Certificate {}: {} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}", c.employee.id, c.months_worked,
            c.total_gross, c.total_social_deductions, c.total_bvg_employee, c.total_quellensteuer,
            c.total_child_allowance, c.total_net,
        ).unwrap();
    }
    out
}

#[tokio::test]
async fn ordinary_months_stay_the_same() {
    let now = results().await;
    if std::env::var_os("UPDATE_PAYROLL_SNAPSHOT").is_some() {
        std::fs::create_dir_all(std::path::Path::new(FILE).parent().unwrap()).unwrap();
        std::fs::write(FILE, &now).unwrap();
    }
    let then = std::fs::read_to_string(FILE).unwrap();
    for (line, (now, then)) in now.lines().zip(then.lines()).enumerate() {
        assert_eq!(now, then, "line {}", line + 1);
    }
    assert_eq!(now.lines().count(), then.lines().count());
}
