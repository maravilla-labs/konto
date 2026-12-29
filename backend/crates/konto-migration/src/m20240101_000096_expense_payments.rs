use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Where to pay a supplier bill: the supplier's IBAN, and what the bill itself
/// says. `payment_reference` is a QR reference, a creditor reference or a message.
const COLUMNS: [(&str, &str); 3] = [
    ("contacts", "iban"),
    ("expenses", "payee_iban"),
    ("expenses", "payment_reference"),
];

const TABLE: &str = "expense_payment_exports";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (table, column) in COLUMNS {
            if !manager.has_column(table, column).await? {
                manager
                    .alter_table(
                        Table::alter()
                            .table(Alias::new(table))
                            .add_column(ColumnDef::new(Alias::new(column)).string().null())
                            .to_owned(),
                    )
                    .await?;
            }
        }

        let required = |name: &str| ColumnDef::new(Alias::new(name)).string().not_null().to_owned();
        manager
            .create_table(
                Table::create()
                    .table(Alias::new(TABLE))
                    .if_not_exists()
                    .col(ColumnDef::new(Alias::new("id")).string().not_null().primary_key())
                    .col(required("message_id"))
                    .col(required("expense_id"))
                    .col(required("bank_account_id"))
                    .col(required("iban"))
                    .col(required("currency"))
                    .col(ColumnDef::new(Alias::new("amount")).decimal_len(15, 2).not_null())
                    .col(ColumnDef::new(Alias::new("execution_date")).date().not_null())
                    .col(ColumnDef::new(Alias::new("created_by")).string().null())
                    .col(ColumnDef::new(Alias::new("created_at")).timestamp().not_null())
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_expense_payment_exports_expense")
                    .table(Alias::new(TABLE))
                    .col(Alias::new("expense_id"))
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Alias::new(TABLE)).if_exists().to_owned())
            .await?;
        for (table, column) in COLUMNS {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(table))
                        .drop_column(Alias::new(column))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}
