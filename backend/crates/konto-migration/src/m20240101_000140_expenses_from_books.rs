use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Expense records made from bookings that already exist. The primary key lets
/// one journal entry belong to one record only.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for sql in [
            "ALTER TABLE expenses ADD COLUMN from_books boolean NOT NULL DEFAULT 0",
            "CREATE TABLE expense_book_links (\
               journal_entry_id varchar NOT NULL PRIMARY KEY, \
               expense_id varchar NOT NULL REFERENCES expenses(id) ON DELETE CASCADE, \
               role varchar NOT NULL)",
            "CREATE INDEX idx_expense_book_links_expense ON expense_book_links (expense_id)",
        ] {
            manager.get_connection().execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
