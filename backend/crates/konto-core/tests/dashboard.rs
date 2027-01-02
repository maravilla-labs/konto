//! The dashboard shows the same income and expenses as the profit and loss report.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::{Datelike, NaiveDate};
use konto_core::services::dashboard_charts_service::DashboardChartsService;
use konto_core::services::dashboard_service::DashboardService;
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::report_service::ReportService;
use konto_db::entities::account;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let q = account::Entity::find().filter(account::Column::Number.eq(number));
    q.one(db).await.unwrap().unwrap_or_else(|| panic!("account {number}")).id
}

async fn book(db: &DatabaseConnection, date: NaiveDate, debit: i32, credit: i32, amount: i64) -> String {
    let line = |account_id, d: i64, c: i64| JournalLineInput {
        account_id,
        debit_amount: Decimal::from(d),
        credit_amount: Decimal::from(c),
        description: None,
        vat_rate_id: None,
    };
    let lines = vec![
        line(account_id(db, debit).await, amount, 0),
        line(account_id(db, credit).await, 0, amount),
    ];
    let (entry, _) = JournalService::create(db, date, "test", None, None, None, None, lines).await.unwrap();
    JournalService::post_entry(db, &entry.id).await.unwrap();
    entry.id
}

#[tokio::test]
async fn reversals_and_reclassifications_are_net() {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let today = chrono::Local::now().date_naive();

    book(&db, today, 6500, 1020, 300).await;
    let wrong = book(&db, today, 4400, 1020, 80).await;
    JournalService::reverse_entry(&db, &wrong, "someone").await.unwrap();
    // Moved to another expense account, and an income taken back by hand.
    book(&db, today, 6510, 6500, 120).await;
    book(&db, today, 1020, 3400, 1000).await;
    book(&db, today, 3400, 1020, 250).await;

    let month = today.with_day(1).unwrap();
    let pl = ReportService::profit_loss(&db, month, today).await.unwrap();
    assert_eq!((pl.total_revenue, pl.total_expenses), (Decimal::from(750), Decimal::from(300)));

    let stats = DashboardService::get_stats(&db).await.unwrap();
    assert_eq!((stats.revenue_mtd, stats.expenses_mtd), (pl.total_revenue, pl.total_expenses));
    let revenue = DashboardChartsService::monthly_revenue(&db, 6).await.unwrap();
    let expenses = DashboardChartsService::monthly_expenses(&db, 6).await.unwrap();
    assert_eq!((revenue.len(), expenses.len()), (6, 6));
    assert_eq!(revenue[5].amount, pl.total_revenue);
    assert_eq!(expenses[5].amount, pl.total_expenses);
    let year = DashboardChartsService::overview(&db, today.year()).await.unwrap();
    assert_eq!((year.total_income, year.total_expenses), (pl.total_revenue, pl.total_expenses));
}
