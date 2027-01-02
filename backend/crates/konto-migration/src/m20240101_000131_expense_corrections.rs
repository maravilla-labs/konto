use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// History of corrected expenses, and what a correction of a paid expense left open.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let name = Alias::new;
        manager
            .create_table(
                Table::create()
                    .table(name("expense_corrections"))
                    .if_not_exists()
                    .col(ColumnDef::new(name("id")).string().not_null().primary_key())
                    .col(ColumnDef::new(name("expense_id")).string().not_null())
                    .col(ColumnDef::new(name("kind")).string().not_null())
                    .col(ColumnDef::new(name("user_id")).string().null())
                    .col(ColumnDef::new(name("old_values")).text().null())
                    .col(ColumnDef::new(name("new_values")).text().null())
                    // SQLite keeps all amounts as REAL, see migration 100.
                    .col(ColumnDef::new(name("open_amount")).double().not_null())
                    .col(ColumnDef::new(name("open_base")).double().not_null())
                    .col(ColumnDef::new(name("journal_entry_id")).string().null())
                    .col(ColumnDef::new(name("created_at")).date_time().not_null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(name("expense_corrections"), name("expense_id"))
                            .to(name("expenses"), name("id")),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Alias::new("expense_corrections")).if_exists().to_owned())
            .await
    }
}
