use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Migration 27 created `invoice_payment`, but Konto uses `invoice_payments`, so
/// no payment could ever be recorded.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let name = Alias::new;
        manager
            .create_table(
                Table::create()
                    .table(name("invoice_payments"))
                    .if_not_exists()
                    .col(ColumnDef::new(name("id")).string().not_null().primary_key())
                    .col(ColumnDef::new(name("invoice_id")).string().not_null())
                    // SQLite keeps all amounts as REAL, see migration 100.
                    .col(ColumnDef::new(name("amount")).double().not_null())
                    .col(ColumnDef::new(name("payment_date")).date().not_null())
                    .col(ColumnDef::new(name("payment_method")).string().null())
                    .col(ColumnDef::new(name("reference")).string().null())
                    .col(ColumnDef::new(name("bank_transaction_id")).string().null())
                    .col(ColumnDef::new(name("journal_entry_id")).string().null())
                    .col(ColumnDef::new(name("created_at")).date_time().not_null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(name("invoice_payments"), name("invoice_id"))
                            .to(name("invoices"), name("id")),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Alias::new("invoice_payments")).if_exists().to_owned())
            .await
    }
}
