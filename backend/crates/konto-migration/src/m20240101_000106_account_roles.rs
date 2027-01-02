use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Roles and the account each of them was booked to until now. Bookings used
/// these numbers whatever the settings said, so the settings are corrected to
/// what really happened. `8590` stays empty when it is missing, because `8000`
/// was used only as long as there was no `8590`.
const ROLES: [(&str, i32, &str); 24] = [
    ("ar_account", 1100, "Debitoren (Accounts Receivable)"),
    ("ap_account", 2000, "Kreditoren (Accounts Payable)"),
    ("bank_default", 1020, "Bank (Default Bank Account)"),
    ("vat_payable", 2200, "MWST Schuld (VAT Payable)"),
    ("vat_receivable", 1170, "Vorsteuer (Input VAT)"),
    ("vat_difference", 3809, "MWST Saldosteuersatz (Net Tax Rate Difference)"),
    ("expense_default", 4400, "Aufwand ohne Kategorie (Expenses Without Category)"),
    ("reminder_fees", 8590, "Mahngebühren (Reminder Fees)"),
    ("retained_earnings", 2970, "Gewinnvortrag (Retained Earnings)"),
    ("annual_result", 2979, "Jahresergebnis (Annual Result)"),
    ("opening_balance", 9100, "Eröffnungsbilanz (Opening Balance)"),
    ("wage_expense", 5000, "Lohnaufwand (Wage Expense)"),
    ("payroll_cost_ahv", 5700, "AHV/IV/EO/ALV"),
    ("payroll_cost_fak", 5710, "FAK"),
    ("payroll_cost_bvg", 5720, "BVG"),
    ("payroll_cost_uvg", 5730, "UVG"),
    ("payroll_cost_ktg", 5740, "KTG"),
    ("payroll_owed_bvg", 2270, "KK BVG"),
    ("payroll_owed_ahv", 2271, "KK AHV/IV/EO/ALV"),
    ("payroll_owed_fak", 2272, "KK FAK"),
    ("payroll_owed_uvg", 2273, "KK UVG"),
    ("payroll_owed_ktg", 2274, "KK KTG"),
    ("payroll_owed_tax", 2279, "KK Quellensteuer"),
    // Nothing is booked to it by itself.
    ("cash_account", 1000, "Kasse (Cash)"),
];

/// Same ranges as `AccountClass::from_swiss_number` had when this was written.
const CLASS: &str = "CASE \
    WHEN number BETWEEN 1000 AND 1099 THEN 'cash' \
    WHEN number BETWEEN 1400 AND 1799 THEN 'fixed_asset' \
    WHEN number BETWEEN 1100 AND 1999 THEN 'current_asset' \
    WHEN number BETWEEN 2100 AND 2199 THEN 'loan' \
    WHEN number BETWEEN 2000 AND 2399 THEN 'current_liability' \
    WHEN number BETWEEN 2400 AND 2799 THEN 'loan' \
    WHEN number BETWEEN 2800 AND 2999 THEN 'equity' \
    WHEN number BETWEEN 3000 AND 3999 THEN 'revenue' \
    WHEN number BETWEEN 4000 AND 4999 THEN 'material' \
    WHEN number BETWEEN 5000 AND 8999 THEN 'expense' \
    WHEN number BETWEEN 9000 AND 9999 THEN 'system' \
    ELSE 'other' END";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        // SQLite keeps what an interrupted migration already did.
        if !manager.has_column("accounts", "account_class").await? {
            db.execute_unprepared(
                "ALTER TABLE accounts ADD COLUMN account_class VARCHAR NOT NULL DEFAULT 'other'",
            )
            .await?;
        }
        db.execute_unprepared(&format!("UPDATE accounts SET account_class = {CLASS}")).await?;

        for (key, number, description) in ROLES {
            let account = format!("(SELECT id FROM accounts WHERE number = {number} LIMIT 1)");
            let id = uuid::Uuid::new_v4();
            db.execute_unprepared(&format!(
                "INSERT INTO default_accounts (id, setting_key, account_id, description) \
                 SELECT '{id}', '{key}', {account}, '{description}' \
                 WHERE NOT EXISTS (SELECT 1 FROM default_accounts WHERE setting_key = '{key}')"
            ))
            .await?;
            if key != "cash_account" {
                db.execute_unprepared(&format!(
                    "UPDATE default_accounts SET account_id = {account}, description = '{description}' \
                     WHERE setting_key = '{key}'"
                ))
                .await?;
            }
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared(
            "DELETE FROM default_accounts WHERE setting_key LIKE 'payroll_%' OR setting_key IN \
             ('vat_difference', 'reminder_fees', 'annual_result', 'opening_balance')",
        )
        .await?;
        db.execute_unprepared("ALTER TABLE accounts DROP COLUMN account_class").await?;
        Ok(())
    }
}
