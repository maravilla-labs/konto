use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The rates and the data of the person a payroll line was calculated with.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("payroll_run_lines", "basis").await? {
            manager
                .get_connection()
                .execute_unprepared("ALTER TABLE payroll_run_lines ADD COLUMN basis TEXT NULL")
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared("ALTER TABLE payroll_run_lines DROP COLUMN basis").await?;
        Ok(())
    }
}
