use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DbBackend, Statement};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// An entry has one reversal at most. Books that already hold two keep both:
/// there a trigger refuses further ones instead of a unique index.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        let doubles = db
            .query_one(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT 1 FROM journal_entries WHERE reverses_id IS NOT NULL \
                 GROUP BY reverses_id HAVING COUNT(*) > 1 LIMIT 1",
            ))
            .await?;
        let guard = if doubles.is_none() {
            "CREATE UNIQUE INDEX IF NOT EXISTS journal_one_reversal ON journal_entries (reverses_id) \
             WHERE reverses_id IS NOT NULL"
        } else {
            "CREATE TRIGGER IF NOT EXISTS journal_one_reversal BEFORE INSERT ON journal_entries \
             WHEN NEW.reverses_id IS NOT NULL AND EXISTS \
             (SELECT 1 FROM journal_entries WHERE reverses_id = NEW.reverses_id) \
             BEGIN SELECT RAISE(ABORT, 'journal_one_reversal'); END"
        };
        db.execute_unprepared(guard).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
