use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Several VAT rates on one bill, and the number the supplier gave it.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        if !manager.has_column("expenses", "supplier_invoice_number").await? {
            db.execute_unprepared("ALTER TABLE expenses ADD COLUMN supplier_invoice_number VARCHAR").await?;
        }
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS expense_vat (\
             id VARCHAR PRIMARY KEY NOT NULL, \
             expense_id VARCHAR NOT NULL REFERENCES expenses (id) ON DELETE CASCADE, \
             position INTEGER NOT NULL, vat_rate_id VARCHAR, \
             net real_decimal(15, 2) NOT NULL, vat_amount real_decimal(15, 2) NOT NULL)",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
