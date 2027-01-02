use sea_orm_migration::prelude::*;

/// A person's say on whether a year-opening booking counts in the balances.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE IF NOT EXISTS opening_decisions (
                    journal_entry_id TEXT NOT NULL PRIMARY KEY,
                    counted BOOLEAN NOT NULL,
                    decided_by TEXT NULL,
                    decided_at TEXT NOT NULL
                )",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared("DROP TABLE IF EXISTS opening_decisions").await?;
        Ok(())
    }
}
