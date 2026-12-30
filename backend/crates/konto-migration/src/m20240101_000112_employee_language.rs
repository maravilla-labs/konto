use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Language of the payslips. Empty means the language of the company.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("employees", "language").await? {
            let db = manager.get_connection();
            db.execute_unprepared("ALTER TABLE employees ADD COLUMN language TEXT NULL").await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("ALTER TABLE employees DROP COLUMN language").await?;
        Ok(())
    }
}
