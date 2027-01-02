use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// VAT returns that were handed in, and entries that correct one of them.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for sql in [
            "CREATE TABLE IF NOT EXISTS vat_returns_filed (id varchar NOT NULL PRIMARY KEY, \
             from_date date_text NOT NULL, to_date date_text NOT NULL, filed_on date_text NOT NULL, \
             user_id varchar, created_at datetime_text NOT NULL)",
            "CREATE TABLE IF NOT EXISTS vat_prior_corrections (journal_entry_id varchar NOT NULL PRIMARY KEY, \
             period_from date_text NOT NULL, period_to date_text NOT NULL)",
        ] {
            manager.get_connection().execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
