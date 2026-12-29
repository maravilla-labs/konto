use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The Id of the bexio journal row an entry came from, so that importing the
/// same journal again adds nothing.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("journal_entries", "bexio_id").await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new("journal_entries"))
                        .add_column(ColumnDef::new(Alias::new("bexio_id")).integer().null())
                        .to_owned(),
                )
                .await?;
        }
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE UNIQUE INDEX IF NOT EXISTS uq_journal_entries_bexio_id \
                 ON journal_entries (bexio_id)",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP INDEX IF EXISTS uq_journal_entries_bexio_id")
            .await?;
        if manager.has_column("journal_entries", "bexio_id").await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new("journal_entries"))
                        .drop_column(Alias::new("bexio_id"))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}
