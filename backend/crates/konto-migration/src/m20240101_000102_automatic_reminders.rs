use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Whether Konto sends payment reminders by itself. NULL: nobody was asked yet,
/// which counts as no.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.has_column("company_settings", "automatic_reminders").await? {
            return Ok(());
        }
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("company_settings"))
                    .add_column(ColumnDef::new(Alias::new("automatic_reminders")).boolean().null())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("company_settings", "automatic_reminders").await? {
            return Ok(());
        }
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("company_settings"))
                    .drop_column(Alias::new("automatic_reminders"))
                    .to_owned(),
            )
            .await
    }
}
