use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// VAT due when paid, and two codes the VAT return keeps in fields of their own.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        if !manager.has_column("company_settings", "vat_on_payment").await? {
            db.execute_unprepared(
                "ALTER TABLE company_settings ADD COLUMN vat_on_payment BOOLEAN NOT NULL DEFAULT 0",
            )
            .await?;
        }
        // German books set up before get the codes too, on the accounts of their siblings.
        for (from, id, code, name, category) in [
            ("vat-ex0", "vat-de-drittland", "AUSL0", "Leistung im Ausland (hier nicht steuerbar)", "zero_outside"),
            ("vat-de-b19", "vat-de-eub19", "13BEU19", "Leistung eines Unternehmers aus der EU, § 13b UStG 19 %", "acquisition"),
        ] {
            db.execute_unprepared(&format!(
                "INSERT OR IGNORE INTO vat_rates (id, code, name, rate, vat_type, vat_category, is_active, \
                 revenue_account_id, tax_account_id, input_account_id) \
                 SELECT '{id}', '{code}', '{name}', rate, vat_type, '{category}', is_active, \
                 revenue_account_id, tax_account_id, input_account_id FROM vat_rates WHERE id = '{from}'"
            ))
            .await?;
        }
        db.execute_unprepared(
            "UPDATE vat_rates SET name = 'Leistung aus dem Drittland u. a., § 13b UStG 19 %' \
             WHERE id = 'vat-de-b19' AND name = 'Leistung aus dem Ausland, § 13b UStG 19 %'",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
