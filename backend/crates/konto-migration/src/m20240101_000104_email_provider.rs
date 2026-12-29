use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// What emails are sent with. Everything set up before is a mail server.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.has_column("email_settings", "provider").await? {
            return Ok(());
        }
        let mut provider = ColumnDef::new(Alias::new("provider"));
        provider.string().not_null().default("smtp");
        manager
            .alter_table(Table::alter().table(Alias::new("email_settings")).add_column(provider).to_owned())
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("email_settings", "provider").await? {
            return Ok(());
        }
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("email_settings"))
                    .drop_column(Alias::new("provider"))
                    .to_owned(),
            )
            .await
    }
}
