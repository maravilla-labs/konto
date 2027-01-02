use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// A VAT rate can name the accounts it books to. Existing rates have none.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in ["revenue_account_id", "tax_account_id", "input_account_id"] {
            if !manager.has_column("vat_rates", column).await? {
                let sql = format!("ALTER TABLE vat_rates ADD COLUMN {column} VARCHAR");
                manager.get_connection().execute_unprepared(&sql).await?;
            }
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
