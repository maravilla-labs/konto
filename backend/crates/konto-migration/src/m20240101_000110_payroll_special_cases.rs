use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Table, column and definition. Amounts are REAL like all others (TD-077).
const COLUMNS: [(&str, &str, &str); 9] = [
    ("employees", "sex", "TEXT NULL"),
    ("employees", "ahv_allowance_waived", "BOOLEAN NOT NULL DEFAULT 0"),
    ("payroll_settings", "ahv_allowance_year", "REAL NOT NULL DEFAULT 16800"),
    ("payroll_settings", "part_month_method", "TEXT NOT NULL DEFAULT 'days_30'"),
    ("payroll_settings", "bvg_part_month", "TEXT NOT NULL DEFAULT 'days'"),
    ("payroll_settings", "thirteenth_payment", "TEXT NULL"),
    ("payroll_settings", "thirteenth_month", "INTEGER NOT NULL DEFAULT 12"),
    ("payroll_settings", "thirteenth_first_month", "INTEGER NOT NULL DEFAULT 6"),
    // How the figures of a line came about. Missing for lines from before.
    ("payroll_run_lines", "details", "TEXT NULL"),
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for (table, column, definition) in COLUMNS {
            if manager.has_column(table, column).await? {
                continue;
            }
            db.execute_unprepared(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"))
                .await?;
            if column == "thirteenth_payment" {
                // The switch for the 13th salary did nothing so far. Where somebody
                // has it on, the company decides first (TD-117).
                db.execute_unprepared(
                    "UPDATE payroll_settings SET thirteenth_payment = 'once' \
                     WHERE NOT EXISTS (SELECT 1 FROM employees WHERE annual_salary_13th = 1)",
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for (table, column, _) in COLUMNS {
            db.execute_unprepared(&format!("ALTER TABLE {table} DROP COLUMN {column}")).await?;
        }
        Ok(())
    }
}
