//! Income and expenses per month for the dashboard: the same accounts and the
//! same net movements as the profit and loss report, so the two agree.

use chrono::{Datelike, NaiveDate};
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::{BTreeMap, HashMap};

use super::report_service::ReportService;

/// `(year, month)` to `(income, expenses)`.
pub type Months = BTreeMap<(i32, u32), (Decimal, Decimal)>;

impl ReportService {
    pub(super) async fn result_by_month(
        db: &DatabaseConnection,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Months, AppError> {
        let db_err = |e: DbErr| AppError::Database(e.to_string());
        let kinds: HashMap<String, String> = account::Entity::find()
            .filter(account::Column::AccountType.is_in(["revenue", "expense"]))
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(|a| (a.id, a.account_type))
            .collect();
        let rows = journal_line::Entity::find()
            .find_also_related(journal_entry::Entity)
            .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
            .filter(journal_entry::Column::Date.gte(from))
            .filter(journal_entry::Column::Date.lte(to))
            .all(db)
            .await
            .map_err(db_err)?;
        let mut months = Months::new();
        for (line, entry) in rows {
            let (Some(entry), Some(kind)) = (entry, kinds.get(&line.account_id)) else { continue };
            let sums = months.entry((entry.date.year(), entry.date.month())).or_default();
            if kind == "revenue" {
                sums.0 += line.credit_amount - line.debit_amount;
            } else {
                sums.1 += line.debit_amount - line.credit_amount;
            }
        }
        Ok(months)
    }
}
