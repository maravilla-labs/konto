//! An entry is reversed once, also when two ask at the same time, and books
//! that already hold two reversals of one entry are kept as they are.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::auth::jwt::JwtService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::journal_reversal::reversed_twice;
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, d).unwrap()
}

async fn count(db: &DatabaseConnection, sql: &str) -> i64 {
    let statement = Statement::from_string(db.get_database_backend(), sql.to_string());
    db.query_one(statement).await.unwrap().unwrap().try_get_by_index(0).unwrap()
}

/// Books in a file, so that several connections can work on them, with one
/// posted entry.
async fn books(name: &str, chart: &str) -> (DatabaseConnection, String) {
    let path = std::env::temp_dir().join(format!("konto-reversal-{name}-{}.db", std::process::id()));
    std::fs::remove_file(&path).ok();
    let mut opts = ConnectOptions::new(format!("sqlite://{}?mode=rwc", path.display()));
    opts.max_connections(5).min_connections(3);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    let input = SetupInput {
        admin_email: "admin@example.com".into(),
        admin_password: "Test-Pass-123".into(),
        admin_full_name: "Erika Muster".into(),
        admin_language: "de".into(),
        company: CompanyInput {
            legal_name: "Muster".into(),
            chart: Some(chart.into()),
            ..Default::default()
        },
    };
    SetupService::complete_setup(&db, &JwtService::new("test", 60, 60), input).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    FiscalYearService::create(&db, "2026", day(1, 1), day(12, 31)).await.unwrap();
    let statement = Statement::from_string(db.get_database_backend(), "SELECT id FROM accounts ORDER BY number LIMIT 2".to_string());
    let accounts: Vec<String> = db.query_all(statement).await.unwrap().iter().map(|r| r.try_get_by_index(0).unwrap()).collect();
    let line = |account: &str, debit: i64, credit: i64| JournalLineInput {
        account_id: account.into(),
        debit_amount: Decimal::from(debit),
        credit_amount: Decimal::from(credit),
        description: None,
        vat_rate_id: None,
    };
    let lines = vec![line(&accounts[0], 10, 0), line(&accounts[1], 0, 10)];
    let (entry, _) = JournalService::create(&db, day(3, 1), "Kasse", Some("K-1".into()), None, None, None, lines).await.unwrap();
    JournalService::post_entry(&db, &entry.id).await.unwrap();
    (db, entry.id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_at_once_reverse_an_entry_once() {
    for (name, chart) in [("german", "de-04"), ("swiss", "ch-kmu")] {
        let (db, entry) = books(name, chart).await;
        let both = (0..4).map(|_| {
            let (db, entry) = (db.clone(), entry.clone());
            tokio::spawn(async move { JournalService::reverse_entry(&db, &entry, "user").await.map(|_| ()) })
        });
        let mut done = 0;
        for task in both.collect::<Vec<_>>() {
            done += usize::from(task.await.unwrap().is_ok());
        }
        assert_eq!(done, 1, "{name}");
        assert_eq!(count(&db, "SELECT COUNT(*) FROM journal_entries").await, 2, "{name}");
        assert!(reversed_twice(&db).await.unwrap().is_empty());
        // The database itself refuses a second one, whoever writes it.
        let second = format!(
            "INSERT INTO journal_entries (id, date, description, status, created_at, updated_at, reverses_id) \
             VALUES ('x', '2026-03-01', 'x', 'draft', '2026-03-01 00:00:00', '2026-03-01 00:00:00', '{entry}')"
        );
        assert!(db.execute_unprepared(&second).await.is_err());
    }
}

#[tokio::test]
async fn books_with_two_reversals_are_kept_and_shown() {
    let (db, entry) = books("older", "ch-kmu").await;
    // As an earlier version could leave them: before the guard existed.
    db.execute_unprepared("DROP INDEX journal_one_reversal; DELETE FROM seaql_migrations WHERE version LIKE '%000127%'")
        .await
        .unwrap();
    for id in ["r1", "r2"] {
        db.execute_unprepared(&format!(
            "INSERT INTO journal_entries (id, date, description, reference, status, created_at, updated_at, reverses_id) \
             VALUES ('{id}', '2026-03-01', 'Reversal of: Kasse', 'REV-K-1', 'reversed', '2026-03-01 00:00:00', \
             '2026-03-01 00:00:00', '{entry}')"
        ))
        .await
        .unwrap();
    }
    Migrator::up(&db, None).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM journal_entries").await, 3);
    let shown = reversed_twice(&db).await.unwrap();
    assert_eq!((shown.len(), shown[0].id.as_str(), shown[0].reversals), (1, entry.as_str(), 2));
    assert!(db.execute_unprepared(&format!("UPDATE journal_entries SET updated_at = updated_at WHERE id = '{entry}'")).await.is_ok());

    // Where nothing noted which entry was reversed, reference and text tell.
    db.execute_unprepared(&format!(
        "UPDATE journal_entries SET reverses_id = NULL WHERE id IN ('r1', 'r2'); \
         UPDATE journal_entries SET status = 'reversed' WHERE id = '{entry}'"
    ))
    .await
    .unwrap();
    let shown = reversed_twice(&db).await.unwrap();
    assert_eq!((shown.len(), shown[0].reversals), (1, 2));
}
