use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Marks an expense whose IBAN a person has to confirm before it is paid.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("expenses", "iban_check").await? {
            manager.get_connection().execute_unprepared("ALTER TABLE expenses ADD COLUMN iban_check VARCHAR").await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
