use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Booking the 13th salary month by month: the switch, off for everybody, and
/// what has been booked so far.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        if !manager.has_column("payroll_settings", "thirteenth_accrual").await? {
            db.execute_unprepared(
                "ALTER TABLE payroll_settings ADD COLUMN thirteenth_accrual BOOLEAN NOT NULL DEFAULT 0",
            )
            .await?;
        }
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS thirteenth_accruals (\
             id TEXT NOT NULL PRIMARY KEY, employee_id TEXT NOT NULL, year INTEGER NOT NULL, \
             gross REAL NOT NULL, contributions REAL NOT NULL, payroll_run_id TEXT NULL, \
             journal_entry_id TEXT NOT NULL, created_at TEXT NOT NULL)",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("DROP TABLE thirteenth_accruals").await?;
        db.execute_unprepared("ALTER TABLE payroll_settings DROP COLUMN thirteenth_accrual").await?;
        Ok(())
    }
}
