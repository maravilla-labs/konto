use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Reminder fees as open items of their own, and the one-time look at overdue
/// invoices before reminders go out by themselves.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for sql in [
            // SQLite keeps all amounts as REAL, see migration 100.
            "ALTER TABLE dunning_entries ADD COLUMN waived_amount double NOT NULL DEFAULT 0",
            "ALTER TABLE invoice_payments ADD COLUMN fee_amount double NOT NULL DEFAULT 0",
            "CREATE TABLE IF NOT EXISTS reminder_confirmations \
             (id varchar NOT NULL PRIMARY KEY, user_id varchar, confirmed_at datetime_text NOT NULL)",
        ] {
            manager.get_connection().execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
