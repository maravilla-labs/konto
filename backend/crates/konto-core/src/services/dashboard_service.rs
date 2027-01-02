use super::{ledger_lines, open_sums};
use super::report_service::ReportService;
use chrono::{Datelike, NaiveDate};
use konto_common::account_class::AccountClass;
use konto_common::error::AppError;
use konto_common::enums::ProjectStatus as ProjectStatusEnum;
use konto_db::entities::{account, contact, journal_entry, project};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct DashboardStats {
    pub account_count: u64,
    pub active_contacts: u64,
    pub journal_entry_count: u64,
    pub active_projects: u64,
    pub revenue_mtd: Decimal,
    pub expenses_mtd: Decimal,
    pub cash_balance: Decimal,
    pub open_invoices_count: u64,
    pub total_outstanding: Decimal,
    pub recent_entries: Vec<RecentEntry>,
}

#[derive(Debug, Serialize)]
pub struct RecentEntry {
    pub id: String,
    pub date: String,
    pub reference: Option<String>,
    pub description: String,
    pub status: String,
}

pub struct DashboardService;

impl DashboardService {
    pub async fn get_stats(db: &DatabaseConnection) -> Result<DashboardStats, AppError> {
        let account_count = account::Entity::find()
            .count(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let active_contacts = contact::Entity::find()
            .filter(contact::Column::IsActive.eq(true))
            .count(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let journal_entry_count = journal_entry::Entity::find()
            .count(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let active_projects = project::Entity::find()
            .filter(project::Column::Status.eq(ProjectStatusEnum::Active.as_str()))
            .count(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let now = chrono::Local::now().date_naive();
        let month_start =
            NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap_or(now);

        let (revenue_mtd, expenses_mtd) = ReportService::result_by_month(db, month_start, now)
            .await?
            .remove(&(now.year(), now.month()))
            .unwrap_or_default();

        // Cash balance: balance of cash and bank accounts
        let cash_balance = Self::cash_balance(db).await?;

        let open_invoices = open_sums::invoices(db).await?;
        let open_invoices_count = open_invoices.len() as u64;
        let total_outstanding: Decimal = open_invoices.iter().map(|(_, open)| *open).sum();

        // Last 10 journal entries
        let recent: Vec<journal_entry::Model> = journal_entry::Entity::find()
            .order_by_desc(journal_entry::Column::Date)
            .limit(10)
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let recent_entries = recent
            .into_iter()
            .map(|e| RecentEntry {
                id: e.id,
                date: e.date.to_string(),
                reference: e.reference,
                description: e.description,
                status: e.status,
            })
            .collect();

        Ok(DashboardStats {
            account_count,
            active_contacts,
            journal_entry_count,
            active_projects,
            revenue_mtd,
            expenses_mtd,
            cash_balance,
            open_invoices_count,
            total_outstanding,
            recent_entries,
        })
    }

    async fn cash_balance(db: &DatabaseConnection) -> Result<Decimal, AppError> {
        let cash: std::collections::HashSet<String> = account::Entity::find()
            .filter(account::Column::AccountClass.eq(AccountClass::Cash.as_str()))
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .into_iter()
            .map(|a| a.id)
            .collect();
        let balance = ledger_lines::counted(db, None, None)
            .await?
            .iter()
            .filter(|(line, _)| cash.contains(&line.account_id))
            .fold(Decimal::ZERO, |acc, (line, _)| acc + line.debit_amount - line.credit_amount);

        Ok(balance)
    }
}
