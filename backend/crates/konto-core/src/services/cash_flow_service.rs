use super::open_sums;
use chrono::NaiveDate;
use konto_common::account_class::{AccountClass, CashFlow};
use konto_common::error::AppError;
use konto_db::entities::{account, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;
use std::collections::HashMap;

use super::chart_service::ChartKind;
use super::{cash_flow_class, ledger_lines};

#[derive(Debug, Serialize, Clone)]
pub struct CashFlowItem {
    pub description: String,
    pub amount: Decimal,
}

#[derive(Debug, Serialize, Clone)]
pub struct CashFlowSection {
    pub label: String,
    pub inflows: Decimal,
    pub outflows: Decimal,
    pub net: Decimal,
    pub items: Vec<CashFlowItem>,
}

#[derive(Debug, Serialize, Clone)]
pub struct CashFlowReport {
    pub sections: Vec<CashFlowSection>,
    pub net_change: Decimal,
    pub opening_balance: Decimal,
    pub closing_balance: Decimal,
    pub reconciliation_difference: Decimal,
    pub from_date: String,
    pub to_date: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct MonthlyCashFlow {
    pub month: String,
    pub inflows: Decimal,
    pub outflows: Decimal,
    pub net: Decimal,
    pub cumulative_balance: Decimal,
}

#[derive(Debug, Serialize, Clone)]
pub struct CashFlowMonthlyReport {
    pub months: Vec<MonthlyCashFlow>,
    pub initial_balance: Decimal,
    pub ending_balance: Decimal,
    pub total_inflows: Decimal,
    pub total_outflows: Decimal,
    pub net_variation: Decimal,
}

#[derive(Debug, Serialize, Clone)]
pub struct AgingBucket {
    pub bucket: String,
    pub count: i64,
    pub total: Decimal,
}

pub struct CashFlowService;

impl CashFlowService {
    pub async fn cash_flow_report(
        db: &DatabaseConnection,
        from_date: NaiveDate,
        to_date: NaiveDate,
    ) -> Result<CashFlowReport, AppError> {
        let chart = ChartKind::of(db).await?;
        let accounts: Vec<account::Model> = account::Entity::find()
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let acct_map: HashMap<String, account::Model> =
            accounts.into_iter().map(|a| (a.id.clone(), a)).collect();

        let posted = ledger_lines::counted(db, None, Some(to_date)).await?;
        let cash = |l: &journal_line::Model| is_cash_account(&acct_map, &l.account_id);
        // Closing balance: all cash movements up to the end date, the real bank balance.
        let closing_balance: Decimal =
            posted.iter().filter(|(l, _)| cash(l)).map(|(l, _)| l.debit_amount - l.credit_amount).sum();
        // Base opening: cash movements before the start date.
        let mut opening_balance: Decimal = posted
            .iter()
            .filter(|(l, e)| e.date < from_date && cash(l))
            .map(|(l, _)| l.debit_amount - l.credit_amount)
            .sum();
        let lines: Vec<journal_line::Model> =
            posted.into_iter().filter(|(_, e)| e.date >= from_date).map(|(l, _)| l).collect();

        let mut entry_lines: HashMap<String, Vec<&journal_line::Model>> = HashMap::new();
        for line in &lines {
            entry_lines
                .entry(line.journal_entry_id.clone())
                .or_default()
                .push(line);
        }

        let mut operating_items: HashMap<String, Decimal> = HashMap::new();
        let mut investing_items: HashMap<String, Decimal> = HashMap::new();
        let mut financing_items: HashMap<String, Decimal> = HashMap::new();

        for lines in entry_lines.values() {
            let cash_lines: Vec<&&journal_line::Model> = lines
                .iter()
                .filter(|l| is_cash_account(&acct_map, &l.account_id))
                .collect();

            if cash_lines.is_empty() {
                continue;
            }

            let counterpart_lines: Vec<&&journal_line::Model> = lines
                .iter()
                .filter(|l| {
                    !is_cash_account(&acct_map, &l.account_id)
                        && flow(&acct_map, &l.account_id)
                            != CashFlow::Exclude
                })
                .collect();

            let cash_net: Decimal = cash_lines
                .iter()
                .map(|l| l.debit_amount - l.credit_amount)
                .sum();

            if cash_net == Decimal::ZERO {
                continue;
            }

            if counterpart_lines.is_empty() {
                // System/opening balance entry (e.g. opening balances 9100 to 1020)
                // Not a cash flow: roll into opening balance so the chain stays consistent
                opening_balance += cash_net;
                continue;
            }

            for cp in &counterpart_lines {
                // What this line puts into or takes out of the money, so that a
                // repayment with interest keeps both signs.
                let allocated = cp.credit_amount - cp.debit_amount;

                let category = acct_map.get(&cp.account_id).map_or(CashFlow::Operating, cash_flow_class::of);
                let acct_label = acct_map
                    .get(&cp.account_id)
                    .map(|a| format!("{} {}", chart.show(a.number), a.name))
                    .unwrap_or_else(|| "Other".to_string());

                let items = match category {
                    CashFlow::Operating => &mut operating_items,
                    CashFlow::Investing => &mut investing_items,
                    CashFlow::Financing => &mut financing_items,
                    CashFlow::Exclude => continue,
                };
                *items.entry(acct_label).or_insert(Decimal::ZERO) += allocated;
            }
        }

        let sections = vec![
            build_section("Operating Activities", operating_items),
            build_section("Investing Activities", investing_items),
            build_section("Financing Activities", financing_items),
        ];

        let net_change: Decimal = sections.iter().map(|s| s.net).sum();
        let expected_closing = opening_balance + net_change;
        let reconciliation_difference = closing_balance - expected_closing;

        Ok(CashFlowReport {
            sections,
            net_change,
            opening_balance,
            closing_balance,
            reconciliation_difference,
            from_date: from_date.to_string(),
            to_date: to_date.to_string(),
        })
    }

    pub async fn ar_aging_report(
        db: &DatabaseConnection,
    ) -> Result<Vec<AgingBucket>, AppError> {
        let open = open_sums::invoices(db).await?;
        Ok(open_sums::aging(open.into_iter().map(|(inv, amount)| (inv.due_date, amount))))
    }

    pub async fn ap_aging_report(db: &DatabaseConnection) -> Result<Vec<AgingBucket>, AppError> {
        let open = open_sums::expenses(db).await?;
        Ok(open_sums::aging(open.into_iter().map(|(exp, amount)| (exp.due_date.unwrap_or(exp.expense_date), amount))))
    }
}

pub(super) fn is_cash_account(acct_map: &HashMap<String, account::Model>, id: &str) -> bool {
    acct_map
        .get(id)
        .is_some_and(is_cash)
}

fn class_of(a: &account::Model) -> AccountClass {
    AccountClass::parse(&a.account_class)
}

pub(super) fn is_cash(a: &account::Model) -> bool {
    class_of(a) == AccountClass::Cash
}

/// The movement of an unknown account counts as operating.
pub(super) fn flow(acct_map: &HashMap<String, account::Model>, account_id: &str) -> CashFlow {
    acct_map.get(account_id).map_or(CashFlow::Operating, |a| class_of(a).cash_flow())
}

fn build_section(label: &str, items: HashMap<String, Decimal>) -> CashFlowSection {
    let mut item_list: Vec<CashFlowItem> = items
        .into_iter()
        .map(|(description, amount)| CashFlowItem { description, amount })
        .collect();
    item_list.sort_by(|a, b| b.amount.abs().cmp(&a.amount.abs()));

    let inflows: Decimal = item_list
        .iter()
        .filter(|i| i.amount > Decimal::ZERO)
        .map(|i| i.amount)
        .sum();
    let outflows: Decimal = item_list
        .iter()
        .filter(|i| i.amount < Decimal::ZERO)
        .map(|i| i.amount)
        .sum();

    CashFlowSection {
        label: label.to_string(),
        inflows,
        outflows,
        net: inflows + outflows,
        items: item_list,
    }
}
