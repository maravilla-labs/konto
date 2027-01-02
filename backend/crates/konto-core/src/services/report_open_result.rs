use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{company_setting, fiscal_year};
use rust_decimal::Decimal;
use sea_orm::*;

use super::account_role::AccountRole;
use super::report_service::{ReportService, TrialBalanceRow};

impl ReportService {
    /// First day of the business year `day` is in. Where years overlap, the one
    /// that began last counts.
    pub async fn year_start(db: &DatabaseConnection, day: NaiveDate) -> Result<NaiveDate, AppError> {
        let db_err = |e: DbErr| AppError::Database(e.to_string());
        let years = fiscal_year::Entity::find().all(db).await.map_err(db_err)?;
        let around = years.iter().filter(|y| y.start_date <= day && day <= y.end_date);
        if let Some(start) = around.map(|y| y.start_date).max() {
            return Ok(start);
        }
        let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
        let month = settings.map_or(1, |s| s.fiscal_year_start_month).clamp(1, 12) as u32;
        let year = if day.month() < month { day.year() - 1 } else { day.year() };
        Ok(NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(day))
    }

    /// Balance sheet accounts at `as_of`, with the result of the running year
    /// (revenue and expenses since `year_start`) on the annual result (2979 in
    /// the Swiss chart) and everything earlier on the retained earnings (2970).
    ///
    /// The result of the running year is exactly what the profit and loss report
    /// shows. Whether years were closed, their results moved by hand or never
    /// touched does not matter: those bookings only move amounts between 2970,
    /// 2979 and the system accounts (9xxx), which are added up here.
    pub(super) async fn balance_sheet_rows(
        db: &DatabaseConnection,
        as_of: NaiveDate,
        year_start: NaiveDate,
    ) -> Result<Vec<TrialBalanceRow>, AppError> {
        let tb = Self::trial_balance(db, Some(as_of)).await?;
        let current = Self::profit_loss(db, year_start, as_of).await?.net_income;
        let retained = AccountRole::RetainedEarnings.find(db).await?;
        let result = AccountRole::AnnualResult.find(db).await?;
        let retained_number = retained.as_ref().map_or(2970, |a| a.number);
        let result_number = result.as_ref().map_or(2979, |a| a.number);

        let sheet = |r: &TrialBalanceRow| matches!(r.account_type.as_str(), "asset" | "liability" | "equity");
        let own = |r: &TrialBalanceRow| r.account_number == retained_number || r.account_number == result_number;
        // Credit positive: what stands on the result accounts and all that is
        // not on the balance sheet yet.
        let all: Decimal = -tb.iter().filter(|r| !sheet(r) || own(r)).map(|r| r.balance).sum::<Decimal>();

        let mut rows: Vec<TrialBalanceRow> = tb.into_iter().filter(|r| sheet(r) && !own(r)).collect();
        for (account, number, name, amount) in [
            (retained, retained_number, "Gewinn-/Verlustvortrag", all - current),
            (result, result_number, "Jahresergebnis", current),
        ] {
            if amount.is_zero() {
                continue;
            }
            rows.push(TrialBalanceRow {
                account_id: account.as_ref().map(|a| a.id.clone()).unwrap_or_default(),
                account_number: number,
                account_name: account.map_or_else(|| name.to_string(), |a| a.name),
                account_type: "equity".to_string(),
                total_debit: (-amount).max(Decimal::ZERO),
                total_credit: amount.max(Decimal::ZERO),
                balance: -amount,
            });
        }
        rows.sort_by_key(|r| r.account_number);
        Ok(rows)
    }
}
