//! Cash flow month by month.

use chrono::{Datelike, NaiveDate};
use konto_common::account_class::CashFlow;
use konto_common::error::AppError;
use konto_db::entities::account;
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::HashMap;

use super::cash_flow_service::{flow, is_cash, is_cash_account, CashFlowMonthlyReport, CashFlowService, MonthlyCashFlow};
use super::ledger_lines;

impl CashFlowService {
    pub async fn monthly_cash_flow(
        db: &DatabaseConnection,
        from_date: NaiveDate,
        to_date: NaiveDate,
    ) -> Result<CashFlowMonthlyReport, AppError> {
        let accounts: Vec<account::Model> = account::Entity::find()
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let acct_map: HashMap<String, account::Model> =
            accounts.into_iter().map(|a| (a.id.clone(), a)).collect();

        let has_cash_accounts = acct_map.values().any(is_cash);
        if !has_cash_accounts {
            return Ok(CashFlowMonthlyReport {
                months: vec![],
                initial_balance: Decimal::ZERO,
                ending_balance: Decimal::ZERO,
                total_inflows: Decimal::ZERO,
                total_outflows: Decimal::ZERO,
                net_variation: Decimal::ZERO,
            });
        }

        let posted = ledger_lines::counted(db, None, Some(to_date)).await?;
        // Base initial balance: cash movements strictly before from_date
        let mut initial_balance: Decimal = posted
            .iter()
            .filter(|(l, e)| e.date < from_date && is_cash_account(&acct_map, &l.account_id))
            .map(|(l, _)| l.debit_amount - l.credit_amount)
            .sum();

        #[derive(Debug, Clone)]
        struct LineWithDate {
            account_id: String,
            debit_amount: Decimal,
            credit_amount: Decimal,
            journal_entry_id: String,
            entry_date: NaiveDate,
        }

        let range_lines: Vec<LineWithDate> = posted
            .into_iter()
            .filter(|(_, e)| e.date >= from_date)
            .map(|(line, e)| LineWithDate {
                account_id: line.account_id,
                debit_amount: line.debit_amount,
                credit_amount: line.credit_amount,
                journal_entry_id: line.journal_entry_id,
                entry_date: e.date,
            })
            .collect();

        // Group by journal entry
        let mut entry_groups: HashMap<String, Vec<&LineWithDate>> = HashMap::new();
        for line in &range_lines {
            entry_groups
                .entry(line.journal_entry_id.clone())
                .or_default()
                .push(line);
        }

        // For each entry, apply same filter: skip if all counterparts are system/excluded
        let mut monthly_map: HashMap<String, (Decimal, Decimal)> = HashMap::new();

        for lines in entry_groups.values() {
            let cash_lines: Vec<&&LineWithDate> = lines
                .iter()
                .filter(|l| is_cash_account(&acct_map, &l.account_id))
                .collect();

            if cash_lines.is_empty() {
                continue;
            }

            let has_real_counterpart = lines.iter().any(|l| {
                !is_cash_account(&acct_map, &l.account_id)
                    && flow(&acct_map, &l.account_id)
                        != CashFlow::Exclude
            });

            let cash_net: Decimal = cash_lines
                .iter()
                .map(|l| l.debit_amount - l.credit_amount)
                .sum();

            if cash_net == Decimal::ZERO {
                continue;
            }

            if !has_real_counterpart {
                // System/opening balance entry — not a flow, roll into initial balance
                initial_balance += cash_net;
                continue;
            }

            let entry_date = cash_lines[0].entry_date;
            let month_key = entry_date.format("%Y-%m").to_string();
            let entry = monthly_map
                .entry(month_key)
                .or_insert((Decimal::ZERO, Decimal::ZERO));
            if cash_net > Decimal::ZERO {
                entry.0 += cash_net;
            } else {
                entry.1 += cash_net;
            }
        }

        // Build ordered month list
        let mut current = from_date;
        let mut months = Vec::new();
        let mut cumulative = initial_balance;
        let mut total_inflows = Decimal::ZERO;
        let mut total_outflows = Decimal::ZERO;

        while current <= to_date {
            let month_key = current.format("%Y-%m").to_string();
            let (inflows, outflows) = monthly_map
                .remove(&month_key)
                .unwrap_or((Decimal::ZERO, Decimal::ZERO));
            let net = inflows + outflows;
            cumulative += net;
            total_inflows += inflows;
            total_outflows += outflows;

            months.push(MonthlyCashFlow {
                month: month_key,
                inflows,
                outflows,
                net,
                cumulative_balance: cumulative,
            });

            let (y, m) = (current.year(), current.month());
            current = if m == 12 {
                NaiveDate::from_ymd_opt(y + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(y, m + 1, 1)
            }
            .unwrap_or(to_date);
            if current > to_date && current != to_date {
                break;
            }
        }

        // Ending balance = real cash on hand (unfiltered, including system entries)
        let total_range_cash: Decimal = range_lines
            .iter()
            .filter(|l| is_cash_account(&acct_map, &l.account_id))
            .map(|l| l.debit_amount - l.credit_amount)
            .sum();
        let ending_balance = initial_balance + total_range_cash;
        let net_variation = total_inflows + total_outflows;

        Ok(CashFlowMonthlyReport {
            months,
            initial_balance,
            ending_balance,
            total_inflows,
            total_outflows,
            net_variation,
        })
    }
}
