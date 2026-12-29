use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{self, ConnectionTrait};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Migration 000030 declared these as `DECIMAL`, which SQLite treats as
/// NUMERIC: a whole number is stored as INTEGER and can no longer be read back
/// as a decimal, so every new expense failed to load. All other amounts are REAL.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for column in ["advances", "total_reimbursement"] {
            let copy = format!("{column}_real");
            // Each step checks what an interrupted earlier run left behind.
            if is_decimal(db, column).await? {
                if !manager.has_column("expenses", &copy).await? {
                    db.execute_unprepared(&format!(
                        "ALTER TABLE expenses ADD COLUMN {copy} REAL NOT NULL DEFAULT 0.0"
                    ))
                    .await?;
                }
                db.execute_unprepared(&format!("UPDATE expenses SET {copy} = {column}")).await?;
                db.execute_unprepared(&format!("ALTER TABLE expenses DROP COLUMN {column}"))
                    .await?;
            }
            if manager.has_column("expenses", &copy).await? {
                db.execute_unprepared(&format!(
                    "ALTER TABLE expenses RENAME COLUMN {copy} TO {column}"
                ))
                .await?;
            }
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

async fn is_decimal<C: ConnectionTrait>(db: &C, column: &str) -> Result<bool, DbErr> {
    let sql = format!(
        "SELECT 1 FROM pragma_table_info('expenses') \
         WHERE name = '{column}' AND upper(type) LIKE 'DECIMAL%'"
    );
    let found = db.query_one(sea_orm::Statement::from_string(db.get_database_backend(), sql)).await?;
    Ok(found.is_some())
}
