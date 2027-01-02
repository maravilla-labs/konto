use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Payroll books withholding tax to 2279, which the standard chart did not have.
/// Books with the other payroll accounts get it, unless the number is in use.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        // Copied from the account beside it, so that further columns fit as well.
        let mut columns = String::from("account_type, parent_id, currency_id, is_active, created_at, updated_at");
        if manager.has_column("accounts", "account_class").await? {
            columns.push_str(", account_class");
        }
        db.execute_unprepared(&format!(
            "INSERT INTO accounts (id, number, name, {columns}) \
             SELECT 'acct-2279', 2279, 'KK Quellensteuer', {columns} FROM accounts \
             WHERE number = 2274 AND NOT EXISTS \
             (SELECT 1 FROM accounts WHERE number = 2279 OR id = 'acct-2279') LIMIT 1"
        ))
        .await?;
        // A deactivated neighbour must not make this one inactive.
        db.execute_unprepared("UPDATE accounts SET is_active = 1 WHERE id = 'acct-2279'").await?;
        Ok(())
    }

    /// The account stays: there may be bookings on it.
    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
