use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The default currency of the settings was never used for the books, which are
/// in the primary currency. From now on both are the same, so the settings show
/// the currency the books are really kept in.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "UPDATE company_settings SET default_currency_id = \
                 (SELECT id FROM currencies WHERE is_primary = 1 LIMIT 1)",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
