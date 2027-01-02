use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// What an employee paid back to the company by bank or in cash.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE IF NOT EXISTS payroll_debt_repayments (id TEXT PRIMARY KEY NOT NULL, \
                 employee_id TEXT NOT NULL REFERENCES employees(id), paid_on TEXT NOT NULL, \
                 amount REAL NOT NULL, journal_entry_id TEXT NOT NULL REFERENCES journal_entries(id), \
                 created_by TEXT NOT NULL, created_at TEXT NOT NULL)",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared("DROP TABLE IF EXISTS payroll_debt_repayments").await?;
        Ok(())
    }
}
