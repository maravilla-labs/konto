use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_db::entities::account;
use rust_decimal::Decimal;
use sea_orm::*;

use super::report_service::{ReportService, TrialBalanceRow};

/// Jahresgewinn oder Jahresverlust
const RESULT_ACCOUNT: i32 = 2979;

impl ReportService {
    /// Trial balance with the result that is still on the revenue and expense
    /// accounts added to 2979, so that the balance sheet balances.
    ///
    /// Closing a year books its result from 2979 to 2970 and leaves the revenue
    /// and expense accounts alone. Their total plus 2979 is therefore exactly
    /// what has not been carried forward yet. System accounts (9xxx) belong to
    /// the result: 9200 is where other software takes it from, and 9100 holds
    /// the result of earlier years that an imported opening balance left out.
    pub(super) async fn balance_sheet_rows(
        db: &DatabaseConnection,
        as_of: NaiveDate,
    ) -> Result<Vec<TrialBalanceRow>, AppError> {
        let mut tb = Self::trial_balance(db, Some(as_of)).await?;
        let open: Vec<&TrialBalanceRow> = tb
            .iter()
            .filter(|r| !matches!(r.account_type.as_str(), "asset" | "liability" | "equity"))
            .collect();
        let debit: Decimal = open.iter().map(|r| r.total_debit).sum();
        let credit: Decimal = open.iter().map(|r| r.total_credit).sum();
        if debit == credit {
            return Ok(tb);
        }
        if !tb.iter().any(|r| r.account_number == RESULT_ACCOUNT) {
            let acct = account::Entity::find()
                .filter(account::Column::Number.eq(RESULT_ACCOUNT))
                .one(db)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
            tb.push(TrialBalanceRow {
                account_id: acct.as_ref().map(|a| a.id.clone()).unwrap_or_default(),
                account_number: RESULT_ACCOUNT,
                account_name: acct.map_or_else(|| "Jahresergebnis".to_string(), |a| a.name),
                account_type: "equity".to_string(),
                total_debit: Decimal::ZERO,
                total_credit: Decimal::ZERO,
                balance: Decimal::ZERO,
            });
            tb.sort_by_key(|r| r.account_number);
        }
        if let Some(row) = tb.iter_mut().find(|r| r.account_number == RESULT_ACCOUNT) {
            row.total_debit += debit;
            row.total_credit += credit;
            row.balance = row.total_debit - row.total_credit;
        }
        Ok(tb)
    }
}
