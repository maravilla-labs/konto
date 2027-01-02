use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Fees booked before payments recorded them: nobody knows whether they were
/// paid, so a person decides.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for sql in [
            "ALTER TABLE dunning_entries ADD COLUMN fee_check varchar",
            "UPDATE dunning_entries SET fee_check = 'check' \
             WHERE journal_entry_id IS NOT NULL AND fee_amount > 0",
        ] {
            manager.get_connection().execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
