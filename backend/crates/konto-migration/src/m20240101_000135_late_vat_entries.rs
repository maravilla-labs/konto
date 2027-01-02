use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// When an entry was noted as belonging to a handed-in return, and which entry
/// it takes back.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for sql in [
            "ALTER TABLE vat_prior_corrections ADD COLUMN noted_on date_text",
            "ALTER TABLE vat_prior_corrections ADD COLUMN reverses varchar",
            "UPDATE vat_prior_corrections SET noted_on = \
             (SELECT date FROM journal_entries WHERE journal_entries.id = journal_entry_id)",
        ] {
            manager.get_connection().execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
