//! Books with made-up people and their payroll runs.

use konto_core::services::payroll_details::PayrollLineDetails;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::settings_service::SettingsService;
use konto_db::entities::payroll_run_line;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

pub const YEAR: i32 = 2027;

pub fn date(text: &str) -> chrono::NaiveDate {
    text.parse().unwrap()
}

pub fn chf(text: &str) -> Decimal {
    text.parse().unwrap()
}

pub struct Books {
    pub db: DatabaseConnection,
}

impl Books {
    pub async fn new() -> Self {
        let books = Self::empty().await;
        books.update().await;
        books
    }

    /// Books in a file, with several connections as the server has them.
    pub async fn on_file(path: &std::path::Path) -> Self {
        let db = konto_db::connection::establish_sqlite(path, None).await.unwrap();
        let books = Self { db };
        let single = konto_db::connection::single_connection(&books.db).await.unwrap();
        Migrator::up(&single, None).await.unwrap();
        books.update().await;
        books
    }

    async fn empty() -> Self {
        let mut opts = ConnectOptions::new("sqlite::memory:");
        opts.max_connections(1);
        Self { db: Database::connect(opts).await.unwrap() }
    }

    /// Books from before a migration. `update` brings them up to date.
    pub async fn before(migration: &str) -> Self {
        let books = Self::empty().await;
        let steps = Migrator::migrations().iter().position(|m| m.name().contains(migration)).unwrap();
        Migrator::up(&books.db, Some(u32::try_from(steps).unwrap())).await.unwrap();
        books
    }

    pub async fn update(&self) {
        Migrator::up(&self.db, None).await.unwrap();
        self.sql("DELETE FROM fiscal_years").await;
        SettingsService::get_or_create(&self.db).await.unwrap();
        self.sql("UPDATE company_settings SET ui_language = 'de'").await;
        self.sql("INSERT INTO users (id, email, password_hash, full_name, role_id, is_active, language, created_at, updated_at) \
             VALUES ('user', 'user@example.com', '-', 'Erika Muster', 'role-admin', 1, 'de', '2026-01-01 00:00:00', \
             '2026-01-01 00:00:00')").await;
    }

    pub async fn sql(&self, statement: &str) {
        self.db.execute_unprepared(statement).await.unwrap_or_else(|e| panic!("{statement}\n{e}"));
    }

    /// `more` sets further columns, as in `sex = 'female'`.
    pub async fn person(&self, id: &str, born: &str, salary: &str, more: &str) {
        self.sql(&format!(
            "INSERT INTO employees (id, first_name, last_name, ahv_number, date_of_birth, street, postal_code, \
             city, country, iban, employment_start, employment_percentage, gross_monthly_salary, status, \
             created_at, updated_at) VALUES ('{id}', 'Erika', '{id}', '756.1234.5678.97', '{born}', 'Musterweg 1', \
             '3000', 'Bern', 'CH', 'CH9300762011623852957', '2020-01-01', 100, {salary}, 'active', \
             '2026-01-01 00:00:00', '2026-01-01 00:00:00')"
        ))
        .await;
        if !more.is_empty() {
            self.set(id, more).await;
        }
    }

    pub async fn set(&self, id: &str, columns: &str) {
        self.sql(&format!("UPDATE employees SET {columns} WHERE id = '{id}'")).await;
    }

    pub async fn rules(&self, columns: &str) {
        self.sql(&format!("UPDATE payroll_settings SET {columns} WHERE year = {YEAR}")).await;
    }

    pub async fn calculate(&self, month: i32) -> (String, Vec<Line>) {
        self.calculate_in(YEAR, month).await
    }

    pub async fn calculate_in(&self, year: i32, month: i32) -> (String, Vec<Line>) {
        let run = PayrollRunService::create(&self.db, month, year).await.unwrap();
        let (_, lines) = PayrollRunService::calculate(&self.db, &run.id).await.unwrap();
        (run.id, lines.into_iter().map(Line::new).collect())
    }

    /// Calculate and approve a month. The line of the only employee.
    pub async fn month(&self, month: i32) -> Line {
        let (run, mut lines) = self.calculate(month).await;
        PayrollRunService::approve(&self.db, &run, "user").await.unwrap();
        lines.remove(0)
    }

    pub async fn month_in(&self, year: i32, month: i32) -> Line {
        let (run, mut lines) = self.calculate_in(year, month).await;
        PayrollRunService::approve(&self.db, &run, "user").await.unwrap();
        lines.remove(0)
    }

    pub async fn months(&self, months: std::ops::RangeInclusive<i32>) -> Vec<Line> {
        let mut all = vec![];
        for month in months {
            all.push(self.month(month).await);
        }
        all
    }
}

pub struct Line {
    pub line: payroll_run_line::Model,
    pub details: PayrollLineDetails,
}

impl Line {
    pub fn new(line: payroll_run_line::Model) -> Self {
        let details = PayrollLineDetails::read(line.details.as_deref()).unwrap();
        Self { line, details }
    }

    pub fn thirteenth(&self) -> Decimal {
        self.details.thirteenth_amount()
    }

    pub fn notices(&self) -> Vec<&str> {
        self.details.notices.iter().map(|n| n.code.as_str()).collect()
    }
}

pub fn sum(lines: &[Line], of: impl Fn(&Line) -> Decimal) -> Decimal {
    lines.iter().map(of).sum()
}
