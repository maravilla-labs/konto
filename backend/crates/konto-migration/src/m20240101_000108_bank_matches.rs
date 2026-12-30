use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Remembers what each bank transaction was matched with and which journal entry
/// that made, so that exactly this can be undone. Also keeps the balances of
/// imported statements, to compare them with the ledger.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let name = Alias::new;
        if !manager.has_column("bank_transactions", "end_to_end_id").await? {
            manager
                .get_connection()
                .execute_unprepared("ALTER TABLE bank_transactions ADD COLUMN end_to_end_id TEXT")
                .await?;
        }
        manager
            .create_table(
                Table::create()
                    .table(name("bank_matches"))
                    .if_not_exists()
                    .col(ColumnDef::new(name("id")).string().not_null().primary_key())
                    .col(ColumnDef::new(name("bank_transaction_id")).string().not_null())
                    .col(ColumnDef::new(name("kind")).string().not_null())
                    .col(ColumnDef::new(name("target_id")).string().null())
                    // SQLite keeps all amounts as REAL, see migration 100.
                    .col(ColumnDef::new(name("amount")).double().not_null())
                    .col(ColumnDef::new(name("journal_entry_id")).string().null())
                    .col(ColumnDef::new(name("payment_id")).string().null())
                    .col(ColumnDef::new(name("status_before")).string().null())
                    .col(ColumnDef::new(name("created_at")).date_time().not_null())
                    .col(ColumnDef::new(name("undone_at")).date_time().null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(name("bank_matches"), name("bank_transaction_id"))
                            .to(name("bank_transactions"), name("id")),
                    )
                    .to_owned(),
            )
            .await?;
        for column in ["bank_transaction_id", "journal_entry_id"] {
            manager
                .create_index(
                    Index::create()
                        .name(format!("idx_bank_matches_{column}"))
                        .table(name("bank_matches"))
                        .col(name(column))
                        .if_not_exists()
                        .to_owned(),
                )
                .await?;
        }
        manager
            .create_table(
                Table::create()
                    .table(name("bank_statements"))
                    .if_not_exists()
                    .col(ColumnDef::new(name("id")).string().not_null().primary_key())
                    .col(ColumnDef::new(name("bank_account_id")).string().not_null())
                    .col(ColumnDef::new(name("import_batch_id")).string().not_null())
                    .col(ColumnDef::new(name("from_date")).date().null())
                    .col(ColumnDef::new(name("to_date")).date().null())
                    .col(ColumnDef::new(name("opening_balance")).double().null())
                    .col(ColumnDef::new(name("closing_balance")).double().null())
                    .col(ColumnDef::new(name("created_at")).date_time().not_null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(name("bank_statements"), name("bank_account_id"))
                            .to(name("bank_accounts"), name("id"))
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in ["bank_statements", "bank_matches"] {
            manager
                .drop_table(Table::drop().table(Alias::new(table)).if_exists().to_owned())
                .await?;
        }
        Ok(())
    }
}
