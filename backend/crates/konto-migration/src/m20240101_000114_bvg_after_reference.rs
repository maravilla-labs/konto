use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Total pension fund rate for somebody who stays insured after the reference
/// age (BVG Art. 33b). Empty means the insurance ends then, as before.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column("employees", "bvg_after_reference_rate").await? {
            let db = manager.get_connection();
            db.execute_unprepared("ALTER TABLE employees ADD COLUMN bvg_after_reference_rate REAL NULL").await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("ALTER TABLE employees DROP COLUMN bvg_after_reference_rate").await?;
        Ok(())
    }
}
