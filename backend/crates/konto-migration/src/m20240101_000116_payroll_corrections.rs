use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Corrections of approved payroll months, settled with a later salary.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE IF NOT EXISTS payroll_corrections (\
                 id TEXT NOT NULL PRIMARY KEY, \
                 employee_id TEXT NOT NULL REFERENCES employees(id), \
                 year INTEGER NOT NULL, month INTEGER NOT NULL, reason TEXT NULL, \
                 old_amounts TEXT NOT NULL, difference TEXT NOT NULL, \
                 thirteenth REAL NOT NULL, details TEXT NOT NULL, basis TEXT NOT NULL, \
                 settled_run_id TEXT NULL, created_by TEXT NOT NULL, created_at TEXT NOT NULL)",
            )
            .await?;
        // One open correction per person and month.
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE UNIQUE INDEX IF NOT EXISTS payroll_corrections_open \
                 ON payroll_corrections (employee_id, year, month) WHERE settled_run_id IS NULL",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared("DROP TABLE payroll_corrections").await?;
        Ok(())
    }
}
