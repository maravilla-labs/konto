use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Personal API keys. The key itself is never stored, only its hash.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let name = Alias::new;
        manager
            .create_table(
                Table::create()
                    .table(name("api_keys"))
                    .if_not_exists()
                    .col(ColumnDef::new(name("id")).string().not_null().primary_key())
                    .col(ColumnDef::new(name("user_id")).string().not_null())
                    .col(ColumnDef::new(name("name")).string().not_null())
                    .col(ColumnDef::new(name("start")).string().not_null())
                    .col(ColumnDef::new(name("key_hash")).string().not_null().unique_key())
                    .col(ColumnDef::new(name("read_only")).boolean().not_null())
                    .col(ColumnDef::new(name("expires_on")).date().null())
                    .col(ColumnDef::new(name("last_used_on")).date().null())
                    .col(ColumnDef::new(name("created_at")).date_time().not_null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(name("api_keys"), name("user_id"))
                            .to(name("users"), name("id"))
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Alias::new("api_keys")).if_exists().to_owned())
            .await
    }
}
