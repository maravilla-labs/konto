use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{self, ConnectionTrait};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Remembers the IBAN an expense was approved with; NULL means unknown. Also
/// repairs two tables of migration 000030 whose foreign key names a table
/// `expense` that does not exist, so SQLite refused every insert.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("expenses", "approved_iban").await? {
            manager
                .get_connection()
                .execute_unprepared("ALTER TABLE expenses ADD COLUMN approved_iban TEXT")
                .await?;
        }
        rebuild(manager, "expense_line", LINE_COLUMNS).await?;
        rebuild(manager, "expense_receipt", RECEIPT_COLUMNS).await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

const LINE_COLUMNS: &[(&str, &str)] = &[
    ("id", "varchar NOT NULL PRIMARY KEY"),
    ("expense_id", "varchar NOT NULL REFERENCES expenses (id) ON DELETE CASCADE"),
    ("position", "integer NOT NULL"),
    ("expense_date", "date_text NOT NULL"),
    ("description", "text NOT NULL"),
    ("air_transport", "real NOT NULL DEFAULT 0.0"),
    ("lodging", "real NOT NULL DEFAULT 0.0"),
    ("fuel_mileage", "real NOT NULL DEFAULT 0.0"),
    ("phone", "real NOT NULL DEFAULT 0.0"),
    ("meals_tips", "real NOT NULL DEFAULT 0.0"),
    ("entertainment", "real NOT NULL DEFAULT 0.0"),
    ("other", "real NOT NULL DEFAULT 0.0"),
    ("line_total", "real NOT NULL DEFAULT 0.0"),
    ("created_at", "datetime_text NOT NULL"),
    ("updated_at", "datetime_text NOT NULL"),
];

const RECEIPT_COLUMNS: &[(&str, &str)] = &[
    ("id", "varchar NOT NULL PRIMARY KEY"),
    ("expense_id", "varchar NOT NULL REFERENCES expenses (id) ON DELETE CASCADE"),
    ("line_id", "varchar"),
    ("file_name", "varchar NOT NULL"),
    ("storage_key", "varchar NOT NULL"),
    ("file_size", "bigint NOT NULL"),
    ("mime_type", "varchar NOT NULL"),
    ("uploaded_at", "datetime_text NOT NULL"),
];

/// Every step may already have been done by an interrupted earlier run.
async fn rebuild(
    manager: &SchemaManager<'_>,
    table: &str,
    columns: &[(&str, &str)],
) -> Result<(), DbErr> {
    let db = manager.get_connection();
    let old = format!("{table}_old");
    let wrong_key =
        format!("SELECT 1 FROM pragma_foreign_key_list('{table}') WHERE \"table\" = 'expense'");
    if finds(db, wrong_key).await? {
        db.execute_unprepared(&format!("ALTER TABLE {table} RENAME TO {old}")).await?;
    }
    let definition: Vec<_> = columns.iter().map(|(name, kind)| format!("{name} {kind}")).collect();
    let definition = definition.join(", ");
    db.execute_unprepared(&format!("CREATE TABLE IF NOT EXISTS {table} ({definition})")).await?;
    if !manager.has_table(&old).await? {
        return Ok(());
    }

    let names: Vec<_> = columns.iter().map(|(name, _)| *name).collect();
    let names = names.join(", ");
    db.execute_unprepared(&format!(
        "INSERT OR IGNORE INTO {table} ({names}) SELECT {names} FROM {old} \
         WHERE expense_id IN (SELECT id FROM expenses)"
    ))
    .await?;
    // Rows of an expense that is gone cannot move. Then the old table stays whole:
    // SQLite refuses to delete single rows from it, because of the wrong key.
    let left = format!("SELECT 1 FROM {old} WHERE id NOT IN (SELECT id FROM {table}) LIMIT 1");
    if !finds(db, left).await? {
        db.execute_unprepared(&format!("DROP TABLE {old}")).await?;
    }
    Ok(())
}

async fn finds<C: ConnectionTrait>(db: &C, sql: String) -> Result<bool, DbErr> {
    let row = db.query_one(sea_orm::Statement::from_string(db.get_database_backend(), sql)).await?;
    Ok(row.is_some())
}
