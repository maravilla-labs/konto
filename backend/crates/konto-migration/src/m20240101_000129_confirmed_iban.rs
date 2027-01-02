use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The IBAN somebody confirmed for a received e-invoice, and who did.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in ["confirmed_iban", "iban_confirmed_by"] {
            if !manager.has_column("expenses", column).await? {
                let add = format!("ALTER TABLE expenses ADD COLUMN {column} VARCHAR");
                manager.get_connection().execute_unprepared(&add).await?;
            }
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
