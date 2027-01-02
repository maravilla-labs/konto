use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// What business letters of a German GmbH or UG have to say (§ 35a GmbHG).
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in ["registered_seat", "register_court", "managing_directors", "supervisory_chair"] {
            if !manager.has_column("company_settings", column).await? {
                let sql = format!("ALTER TABLE company_settings ADD COLUMN {column} VARCHAR");
                manager.get_connection().execute_unprepared(&sql).await?;
            }
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
