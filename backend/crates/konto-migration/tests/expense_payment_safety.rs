//! Migration 000101 against the states earlier versions can have left behind.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use konto_migration::Migrator;
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection, Statement};
use sea_orm_migration::MigratorTrait;

const LINE: &str = "INSERT INTO expense_line (id, expense_id, position, expense_date, description, \
    lodging, created_at, updated_at) VALUES ('l', 'e', 1, '2026-01-01', 'Hotel', 120.5, \
    '2026-01-01 00:00:00', '2026-01-01 00:00:00')";

/// The migrated database just before 000101, with one expense.
async fn before() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    let steps = Migrator::migrations()
        .iter()
        .position(|m| m.name().starts_with("m20240101_000101"))
        .unwrap();
    Migrator::up(&db, Some(u32::try_from(steps).unwrap())).await.unwrap();
    let expense = "INSERT INTO expenses (id, description, amount, currency_id, vat_amount, total, \
        expense_date, status, created_at, updated_at) VALUES ('e', 'Bill', 1.0, 'cur-chf', 0.0, 1.0, \
        '2026-01-01', 'approved', '2026-01-01 00:00:00', '2026-01-01 00:00:00')";
    db.execute_unprepared(expense).await.unwrap();
    db
}

fn receipt(id: &str, expense: &str) -> String {
    format!(
        "INSERT INTO expense_receipt (id, expense_id, file_name, storage_key, file_size, mime_type, \
         uploaded_at) VALUES ('{id}', '{expense}', 'a.pdf', 'k', 9, 'application/pdf', '2026-01-01 00:00:00')"
    )
}

async fn value(db: &DatabaseConnection, sql: &str) -> String {
    let sql = format!("SELECT CAST(({sql}) AS TEXT) AS v");
    let row = db.query_one(Statement::from_string(db.get_database_backend(), sql)).await;
    row.unwrap().unwrap().try_get::<Option<String>>("", "v").unwrap().unwrap_or_default()
}

async fn check_repaired(db: &DatabaseConnection) {
    for table in ["expense_line", "expense_receipt"] {
        let key = format!("SELECT \"table\" || on_delete FROM pragma_foreign_key_list('{table}')");
        assert_eq!(value(db, &key).await, "expensesCASCADE");
        let broken = format!("SELECT COUNT(*) FROM pragma_foreign_key_check('{table}')");
        assert_eq!(value(db, &broken).await, "0");
    }
    assert_eq!(value(db, "SELECT COUNT(*) FROM expenses WHERE approved_iban IS NOT NULL").await, "0");
}

#[tokio::test]
async fn receipts_and_lines_can_be_stored_and_old_rows_stay() {
    let db = before().await;
    assert!(db.execute_unprepared(&receipt("r", "e")).await.is_err(), "the bug");
    db.execute_unprepared("PRAGMA foreign_keys = OFF").await.unwrap();
    for sql in [LINE, &receipt("r", "e"), &receipt("lost", "gone")] {
        db.execute_unprepared(sql).await.unwrap();
    }
    db.execute_unprepared("PRAGMA foreign_keys = ON").await.unwrap();

    Migrator::up(&db, None).await.unwrap();

    check_repaired(&db).await;
    assert_eq!(value(&db, "SELECT lodging FROM expense_line").await, "120.5");
    assert_eq!(value(&db, "SELECT group_concat(id) FROM expense_receipt").await, "r");
    let tables = "SELECT group_concat(name) FROM sqlite_master WHERE name LIKE 'expense%_old'";
    assert_eq!(value(&db, tables).await, "expense_receipt_old", "kept for the row without expense");
    assert_eq!(value(&db, "SELECT COUNT(*) FROM expense_receipt_old WHERE id = 'lost'").await, "1");
    db.execute_unprepared(&receipt("new", "e")).await.unwrap();
    db.execute_unprepared("DELETE FROM expenses").await.unwrap();
    assert_eq!(value(&db, "SELECT COUNT(*) FROM expense_receipt").await, "0");
}

#[tokio::test]
async fn an_interrupted_run_is_completed() {
    for steps in 1..=3 {
        let db = before().await;
        db.execute_unprepared("PRAGMA foreign_keys = OFF").await.unwrap();
        db.execute_unprepared(LINE).await.unwrap();
        db.execute_unprepared("PRAGMA foreign_keys = ON").await.unwrap();
        for sql in [
            "ALTER TABLE expenses ADD COLUMN approved_iban TEXT",
            "ALTER TABLE expense_line RENAME TO expense_line_old",
            "ALTER TABLE expense_receipt RENAME TO expense_receipt_old",
        ]
        .iter()
        .take(steps)
        {
            db.execute_unprepared(sql).await.unwrap();
        }

        Migrator::up(&db, None).await.unwrap();

        check_repaired(&db).await;
        assert_eq!(value(&db, "SELECT COUNT(*) FROM expense_line").await, "1", "{steps}");
        assert_eq!(value(&db, "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '%_old'").await, "0");
    }
}
