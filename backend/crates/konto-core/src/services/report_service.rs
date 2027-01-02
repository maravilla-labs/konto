use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_common::enums::JournalStatus;
use konto_db::entities::{account, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::HashMap;

pub use super::report_types::*;
use super::ch_account_groups;
use super::{ledger_lines, year_openings};

pub struct ReportService;

impl ReportService {
    pub async fn trial_balance(
        db: &DatabaseConnection,
        as_of: Option<NaiveDate>,
    ) -> Result<Vec<TrialBalanceRow>, AppError> {
        let rows = ledger_lines::counted(db, None, as_of).await?;
        sum_by_account(db, rows).await
    }

    pub async fn balance_sheet(
        db: &DatabaseConnection,
        as_of: NaiveDate,
    ) -> Result<BalanceSheet, AppError> {
        let year_start = Self::year_start(db, as_of).await?;
        let tb = Self::balance_sheet_rows(db, as_of, year_start).await?;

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
        let rows = ledger_lines::counted(db, Some(from_date), Some(to_date)).await?;
        let all = sum_by_account(db, rows).await?;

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

        // Repeated year openings are listed, but do not move the balance.
        let left_out = year_openings::find(db).await?.left_out();
        let mut result = Vec::new();
        let mut running = Decimal::ZERO;

        for (line, entry_opt) in rows {
            let counted = !left_out.contains(&line.journal_entry_id);
            if counted {
                running += line.debit_amount - line.credit_amount;
            }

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
                counted,
            });
        }

        Ok(result)
    }

    /// Swiss grouped balance sheet per KMU Kontenrahmen.
    pub async fn swiss_balance_sheet(
        db: &DatabaseConnection,
        as_of: NaiveDate,
    ) -> Result<SwissBalanceSheet, AppError> {
        let year_start = Self::year_start(db, as_of).await?;
        Self::swiss_balance_sheet_for(db, as_of, year_start).await
    }

    /// The balance sheet at `as_of` of the business year that began on `year_start`.
    pub async fn swiss_balance_sheet_for(
        db: &DatabaseConnection,
        as_of: NaiveDate,
        year_start: NaiveDate,
    ) -> Result<SwissBalanceSheet, AppError> {
        let tb = Self::balance_sheet_rows(db, as_of, year_start).await?;
        let (assets, liabilities) = ch_account_groups::balance_sheet_sections(&tb);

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

        let sections = ch_account_groups::income_statement_sections(&all_rows);

        let section_total = |key: &str| -> Decimal {
            sections.iter().find(|s| s.key == key).map(|s| s.total).unwrap_or(Decimal::ZERO)
        };

        let operating_revenue = section_total("operating_revenue");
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
        let net_result = ebt
            - section_total("operating_side_result")
            - extraordinary
            - taxes
            - section_total("other_result");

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

/// Debit and credit per account, in the order of the account numbers.
async fn sum_by_account(
    db: &DatabaseConnection,
    rows: Vec<(journal_line::Model, journal_entry::Model)>,
) -> Result<Vec<TrialBalanceRow>, AppError> {
    let accounts: HashMap<String, account::Model> = account::Entity::find()
        .all(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .into_iter()
        .map(|a| (a.id.clone(), a))
        .collect();
    let mut map: HashMap<String, TrialBalanceRow> = HashMap::new();
    for (line, _) in rows {
        let Some(acct) = accounts.get(&line.account_id) else { continue };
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
    let mut result: Vec<TrialBalanceRow> = map.into_values().collect();
    result.sort_by_key(|r| r.account_number);
    Ok(result)
}

/// Turns debit minus credit into credit minus debit, as liabilities, equity and
/// revenue are read, and back.
fn opposite_sign(row: &TrialBalanceRow) -> TrialBalanceRow {
    TrialBalanceRow { balance: -row.balance, ..row.clone() }
}
