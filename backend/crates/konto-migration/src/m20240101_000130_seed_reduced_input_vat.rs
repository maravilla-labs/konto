use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Input VAT at the reduced and the accommodation rate. Which box of the VAT
/// return it counts in follows from the account, so one code per rate is enough.
/// A company's own input code with the same rate is left alone and not doubled.
pub const SQL: &str = "INSERT OR IGNORE INTO vat_rates (id, code, name, rate, vat_type, vat_category, is_active) \
    SELECT seed.column1, seed.column2, seed.column3, seed.column4, 'input', 'standard', 1 \
    FROM (VALUES ('vat-vm26', 'VM26', 'Vorsteuer 2.6%', 2.6), ('vat-vm38', 'VM38', 'Vorsteuer 3.8%', 3.8)) AS seed \
    WHERE NOT EXISTS (SELECT 1 FROM vat_rates v WHERE v.vat_type = 'input' AND v.vat_category = 'standard' \
    AND ABS(v.rate - seed.column4) < 0.001)";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(SQL).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Bookings may use the codes, so they stay.
        Ok(())
    }
}
