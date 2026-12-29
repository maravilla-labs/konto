use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// VAT codes for services bought abroad (Bezugsteuer). A user's own code of
/// the same name wins.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "INSERT OR IGNORE INTO vat_rates \
                 (id, code, name, rate, vat_type, vat_category, is_active) VALUES \
                 ('vat-bz81', 'BZ81', 'Bezugsteuer 8.1%', 8.10, 'input', 'acquisition', 1), \
                 ('vat-bz26', 'BZ26', 'Bezugsteuer 2.6%', 2.60, 'input', 'acquisition', 1)",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Bookings may use the codes, so they stay.
        Ok(())
    }
}
