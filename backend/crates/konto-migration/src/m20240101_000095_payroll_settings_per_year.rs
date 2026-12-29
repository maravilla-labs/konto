use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Statutory amounts that changed on 1 January 2027: column, 2025/2026, 2027.
/// Contribution rates and the ALV/UVG maximum stayed the same (TD-072).
const STATUTORY: [(&str, i32, i32); 4] = [
    ("bvg_entry_threshold", 22680, 23040),
    ("bvg_coordination_deduction", 26460, 26880),
    ("bvg_min_insured_salary", 3780, 3840),
    ("bvg_max_insured_salary", 64260, 65280),
];

const RATES: &str = "ahv_iv_eo_rate_employee, ahv_iv_eo_rate_employer, alv_rate_employee, \
    alv_rate_employer, alv_salary_cap, bvg_coordination_deduction, bvg_entry_threshold, \
    bvg_min_insured_salary, bvg_max_insured_salary, bvg_rate2534, bvg_rate3544, bvg_rate4554, \
    bvg_rate5565, bvg_risk_rate, bvg_employer_share_pct, nbu_rate_employee, bu_rate_employer, \
    ktg_rate_employee, ktg_rate_employer, fak_rate_employer, uvg_max_salary, \
    payment_bank_account_id, company_clearing_number, created_at, updated_at";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        // The one existing set becomes the set for 2026.
        if !manager.has_column("payroll_settings", "year").await? {
            db.execute_unprepared(
                "ALTER TABLE payroll_settings ADD COLUMN year INTEGER NOT NULL DEFAULT 2026",
            )
            .await?;
        }

        // 2025 had the same figures as 2026. Runs of other years were calculated
        // with this set too, so it is what their payslips have to show.
        db.execute_unprepared(&format!(
            "INSERT INTO payroll_settings (id, year, {RATES}) \
             SELECT 'payroll-settings-' || y.new_year, y.new_year, {RATES} \
             FROM payroll_settings s CROSS JOIN (SELECT 2025 AS new_year UNION SELECT 2027 \
                 UNION SELECT period_year FROM payroll_runs) y \
             WHERE s.year = 2026 \
             AND NOT EXISTS (SELECT 1 FROM payroll_settings o WHERE o.year = y.new_year)"
        ))
        .await?;

        // Only the statutory amounts move, and only where the standard amount was
        // in use: a pension plan with its own coordination deduction keeps it.
        for (column, old, new) in STATUTORY {
            db.execute_unprepared(&format!(
                "UPDATE payroll_settings SET {column} = {new} WHERE year = 2027 AND {column} = {old}"
            ))
            .await?;
            // Someone may have typed the 2027 amounts in before this update.
            db.execute_unprepared(&format!(
                "UPDATE payroll_settings SET {column} = {old} WHERE year IN (2025, 2026) AND {column} = {new}"
            ))
            .await?;
        }

        if let Err(e) = db
            .execute_unprepared(
                "CREATE UNIQUE INDEX IF NOT EXISTS uq_payroll_settings_year ON payroll_settings (year)",
            )
            .await
        {
            tracing::warn!("payroll_settings has two sets for one year, no unique index added: {e}");
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS uq_payroll_settings_year").await?;
        db.execute_unprepared("DELETE FROM payroll_settings WHERE year <> 2026").await?;
        db.execute_unprepared("ALTER TABLE payroll_settings DROP COLUMN year").await?;
        Ok(())
    }
}
