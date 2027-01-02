use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Unpaid leave of employees, with the dates it starts and ends.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE IF NOT EXISTS employee_leaves (\
                 id TEXT NOT NULL PRIMARY KEY, \
                 employee_id TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE, \
                 start_date TEXT NOT NULL, end_date TEXT NOT NULL, \
                 bvg_continues BOOLEAN NOT NULL DEFAULT 1, created_at TEXT NOT NULL)",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared("DROP TABLE employee_leaves").await?;
        Ok(())
    }
}
