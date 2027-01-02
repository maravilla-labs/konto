use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The 0 % code for services whose place is abroad (VAT return box 221). A
/// company's own code for that is left alone and not doubled.
pub const SQL: &str = "INSERT OR IGNORE INTO vat_rates (id, code, name, rate, vat_type, vat_category, is_active) \
    SELECT 'vat-abroad0', 'SA0', 'Services Abroad 0%', 0.00, 'output', 'zero_abroad', 1 \
    WHERE NOT EXISTS (SELECT 1 FROM vat_rates WHERE vat_category = 'zero_abroad' OR code = 'SA0')";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(SQL).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Bookings may use the code, so it stays.
        Ok(())
    }
}
