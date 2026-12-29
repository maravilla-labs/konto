use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_common::enums::JournalStatus;
use konto_db::entities::{account, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::HashMap;

pub use super::report_types::*;
use super::ch_account_groups;

pub struct ReportService;

impl ReportService {
    pub async fn trial_balance(
        db: &DatabaseConnection,
        as_of: Option<NaiveDate>,
    ) -> Result<Vec<TrialBalanceRow>, AppError> {
        let mut query = journal_line::Entity::find()
            .inner_join(journal_entry::Entity)
            .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()));

        if let Some(date) = as_of {
            query = query.filter(journal_entry::Column::Date.lte(date));
        }

        let rows: Vec<(journal_line::Model, Option<account::Model>)> = query
            .find_also_related(account::Entity)
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut map: HashMap<String, TrialBalanceRow> = HashMap::new();

        for (line, acct_opt) in rows {
            if let Some(acct) = acct_opt {
                let entry = map.entry(acct.id.clone()).or_insert(TrialBalanceRow {
                    account_id: acct.id.clone(),
                    account_number: acct.number,
                    account_name: acct.name.clone(),
                    account_type: acct.account_type.clone(),
                    total_debit: Decimal::ZERO,
                    total_credit: Decimal::ZERO,
                    balance: Decimal::ZERO,
                });
                entry.total_debit += line.debit_amount;
                entry.total_credit += line.credit_amount;
                entry.balance = entry.total_debit - entry.total_credit;
            }
        }

        let mut result: Vec<TrialBalanceRow> = map.into_values().collect();
        result.sort_by_key(|r| r.account_number);
        Ok(result)
    }

    pub async fn balance_sheet(
        db: &DatabaseConnection,
        as_of: NaiveDate,
    ) -> Result<BalanceSheet, AppError> {
        let tb = Self::balance_sheet_rows(db, as_of).await?;

        let assets: Vec<TrialBalanceRow> = tb
            .iter()
            .filter(|r| r.account_type == "asset")
            .cloned()
            .collect();
        let liabilities: Vec<TrialBalanceRow> = tb
            .iter()
            .filter(|r| r.account_type == "liability")
            .map(opposite_sign)
            .collect();
        let equity: Vec<TrialBalanceRow> = tb
            .iter()
            .filter(|r| r.account_type == "equity")
            .map(opposite_sign)
            .collect();

        let total_assets: Decimal = assets.iter().map(|r| r.balance).sum();
        let total_liab: Decimal = liabilities.iter().map(|r| r.balance).sum();
        let total_eq: Decimal = equity.iter().map(|r| r.balance).sum();

        Ok(BalanceSheet {
            as_of: as_of.to_string(),
            assets,
            liabilities,
            equity,
            total_assets,
            total_liabilities_equity: total_liab + total_eq,
        })
    }

    pub async fn profit_loss(
        db: &DatabaseConnection,
        from_date: NaiveDate,
        to_date: NaiveDate,
    ) -> Result<ProfitLoss, AppError> {
        let rows: Vec<(journal_line::Model, Option<account::Model>)> =
            journal_line::Entity::find()
                .inner_join(journal_entry::Entity)
                .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
                .filter(journal_entry::Column::Date.gte(from_date))
                .filter(journal_entry::Column::Date.lte(to_date))
                .find_also_related(account::Entity)
                .all(db)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;

        let mut map: HashMap<String, TrialBalanceRow> = HashMap::new();

        for (line, acct_opt) in rows {
            if let Some(acct) = acct_opt {
                let entry = map.entry(acct.id.clone()).or_insert(TrialBalanceRow {
                    account_id: acct.id.clone(),
                    account_number: acct.number,
                    account_name: acct.name.clone(),
                    account_type: acct.account_type.clone(),
                    total_debit: Decimal::ZERO,
                    total_credit: Decimal::ZERO,
                    balance: Decimal::ZERO,
                });
                entry.total_debit += line.debit_amount;
                entry.total_credit += line.credit_amount;
                entry.balance = entry.total_debit - entry.total_credit;
            }
        }

        let mut all: Vec<TrialBalanceRow> = map.into_values().collect();
        all.sort_by_key(|r| r.account_number);

        let revenue: Vec<TrialBalanceRow> = all
            .iter()
            .filter(|r| r.account_type == "revenue")
            .map(opposite_sign)
            .collect();
        let expenses: Vec<TrialBalanceRow> = all
            .iter()
            .filter(|r| r.account_type == "expense")
            .cloned()
            .collect();

        let total_revenue: Decimal = revenue.iter().map(|r| r.balance).sum();
        let total_expenses: Decimal = expenses.iter().map(|r| r.total_debit - r.total_credit).sum();

        Ok(ProfitLoss {
            from_date: from_date.to_string(),
            to_date: to_date.to_string(),
            revenue,
            expenses,
            total_revenue,
            total_expenses,
            net_income: total_revenue - total_expenses,
        })
    }

    pub async fn account_ledger(
        db: &DatabaseConnection,
        account_id: &str,
        from_date: Option<NaiveDate>,
        to_date: Option<NaiveDate>,
    ) -> Result<Vec<LedgerLine>, AppError> {
        let mut query = journal_line::Entity::find()
            .find_also_related(journal_entry::Entity)
            .filter(journal_line::Column::AccountId.eq(account_id))
            .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()));

        if let Some(from) = from_date {
            query = query.filter(journal_entry::Column::Date.gte(from));
        }
        if let Some(to) = to_date {
            query = query.filter(journal_entry::Column::Date.lte(to));
        }

        let rows: Vec<(journal_line::Model, Option<journal_entry::Model>)> = query
            .order_by_asc(journal_entry::Column::Date)
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut result = Vec::new();
        let mut running = Decimal::ZERO;

        for (line, entry_opt) in rows {
            running += line.debit_amount - line.credit_amount;

            let (date_str, desc) = match entry_opt {
                Some(e) => (e.date.to_string(), e.description),
                None => (String::new(), String::new()),
            };

            result.push(LedgerLine {
                date: date_str,
                entry_id: line.journal_entry_id,
                description: desc,
                debit: line.debit_amount,
                credit: line.credit_amount,
                running_balance: running,
            });
        }

        Ok(result)
    }

    /// Swiss grouped balance sheet per KMU Kontenrahmen.
    pub async fn swiss_balance_sheet(
        db: &DatabaseConnection,
        as_of: NaiveDate,
    ) -> Result<SwissBalanceSheet, AppError> {
        let tb = Self::balance_sheet_rows(db, as_of).await?;

        let asset_defs = ch_account_groups::ch_balance_sheet_assets();
        let liab_defs = ch_account_groups::ch_balance_sheet_liabilities();

        let assets = ch_account_groups::build_grouped_sections(&asset_defs, &tb, false);
        let liabilities = ch_account_groups::build_grouped_sections(&liab_defs, &tb, true);

        let total_assets: Decimal = assets.iter().map(|s| s.total).sum();
        let total_liabilities: Decimal = liabilities.iter().map(|s| s.total).sum();

        Ok(SwissBalanceSheet {
            as_of: as_of.to_string(),
            assets,
            liabilities,
            total_assets,
            total_liabilities,
        })
    }

    /// Swiss grouped income statement per KMU Kontenrahmen with subtotals.
    pub async fn swiss_income_statement(
        db: &DatabaseConnection,
        from_date: NaiveDate,
        to_date: NaiveDate,
    ) -> Result<SwissIncomeStatement, AppError> {
        let pl = Self::profit_loss(db, from_date, to_date).await?;
        // The groups expect debit minus credit for every row, so turn revenue back.
        let mut all_rows: Vec<TrialBalanceRow> = pl.revenue.iter().map(opposite_sign).collect();
        all_rows.extend(pl.expenses);

        let section_defs = ch_account_groups::ch_income_statement_sections();
        let sections = ch_account_groups::build_grouped_sections(&section_defs, &all_rows, false);

        let section_total = |key: &str| -> Decimal {
            sections.iter().find(|s| s.key == key).map(|s| s.total).unwrap_or(Decimal::ZERO)
        };

        // Revenue accounts have credit balances (negative in debit-centric view)
        let operating_revenue = -section_total("operating_revenue");
        let material_expense = section_total("material_expense");
        let personnel_expense = section_total("personnel_expense");
        let other_opex = section_total("other_opex");
        let depreciation = section_total("depreciation");
        let financial_result = section_total("financial_result");
        let extraordinary = section_total("extraordinary");
        let taxes = section_total("taxes");

        let gross_profit_material = operating_revenue - material_expense;
        let gross_profit_personnel = gross_profit_material - personnel_expense;
        let ebitda = gross_profit_personnel - other_opex;
        let ebit = ebitda - depreciation;
        let ebt = ebit - financial_result;
        let net_result = ebt - extraordinary - taxes;

        Ok(SwissIncomeStatement {
            from_date: from_date.to_string(),
            to_date: to_date.to_string(),
            sections,
            subtotals: SwissIncomeSubtotals {
                operating_revenue,
                gross_profit_material,
                gross_profit_personnel,
                ebitda,
                ebit,
                ebt,
                net_result,
            },
        })
    }
}

/// Turns debit minus credit into credit minus debit, as liabilities, equity and
/// revenue are read, and back.
fn opposite_sign(row: &TrialBalanceRow) -> TrialBalanceRow {
    TrialBalanceRow { balance: -row.balance, ..row.clone() }
}
