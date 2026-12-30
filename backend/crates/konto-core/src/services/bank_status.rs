//! How far the reconciliation of a bank account is.
use chrono::NaiveDate;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{bank_account, bank_statement, bank_transaction, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;

use super::bank_match_targets::moved;
use super::bank_reconciliation_service::{db_err, BankReconciliationService};
use super::exchange_rate_service::ExchangeRateService;

#[derive(Debug, Clone)]
pub struct BankStatus {
    pub bank_account: bank_account::Model,
    pub unmatched_count: u64,
    pub unmatched_sum: Decimal,
    pub ignored_count: u64,
    /// Day of the last known balance, else the last transaction.
    pub as_of: Option<NaiveDate>,
    pub bank_balance: Option<Decimal>,
    /// The ledger account on that day, in the ledger currency.
    pub ledger_balance: Option<Decimal>,
    /// Bank minus ledger. `None` if a balance is missing or the currencies differ.
    pub difference: Option<Decimal>,
}

impl BankReconciliationService {
    pub async fn status(db: &DatabaseConnection) -> Result<Vec<BankStatus>, AppError> {
        let base = ExchangeRateService::base_currency(db).await?.id;
        let accounts = bank_account::Entity::find().order_by_asc(bank_account::Column::Name).all(db).await.map_err(db_err)?;
        let mut all = Vec::new();
        for account in accounts {
            all.push(of_account(db, account, &base).await?);
        }
        Ok(all)
    }
}

async fn of_account(db: &DatabaseConnection, account: bank_account::Model, base: &str) -> Result<BankStatus, AppError> {
    use bank_transaction::Column as Tx;
    let transactions = bank_transaction::Entity::find().filter(Tx::BankAccountId.eq(&account.id)).all(db).await.map_err(db_err)?;
    let with = |status: &'static str| transactions.iter().filter(move |t| t.status == status);
    let last = bank_statement::Entity::find()
        .filter(bank_statement::Column::BankAccountId.eq(&account.id))
        .filter(bank_statement::Column::ClosingBalance.is_not_null())
        .filter(bank_statement::Column::ToDate.is_not_null())
        .order_by_desc(bank_statement::Column::ToDate)
        .order_by_desc(bank_statement::Column::CreatedAt)
        .one(db).await.map_err(db_err)?;
    let bank_balance = last.as_ref().and_then(|s| s.closing_balance);
    let as_of = last.and_then(|s| s.to_date).or_else(|| transactions.iter().map(|t| t.transaction_date).max());

    let ledger_balance = match (&account.account_id, as_of) {
        (Some(ledger), Some(day)) => Some(balance(db, ledger, day).await?),
        _ => None,
    };
    let in_base = account.currency_id.as_deref().is_none_or(|c| c == base);
    let difference = bank_balance.zip(ledger_balance).filter(|_| in_base).map(|(bank, ledger)| bank - ledger);
    Ok(BankStatus {
        unmatched_count: with("unmatched").count() as u64,
        unmatched_sum: with("unmatched").map(|t| t.amount).sum(),
        ignored_count: with("ignored").count() as u64,
        bank_account: account,
        as_of,
        bank_balance,
        ledger_balance,
        difference,
    })
}

async fn balance(db: &DatabaseConnection, ledger: &str, day: NaiveDate) -> Result<Decimal, AppError> {
    use journal_entry::Column as Entry;
    let posted = journal_entry::Entity::find().select_only().column(Entry::Id)
        .filter(Entry::Status.eq(JournalStatus::Posted.as_str()))
        .filter(Entry::Date.lte(day)).into_query();
    let lines = journal_line::Entity::find()
        .filter(journal_line::Column::AccountId.eq(ledger))
        .filter(journal_line::Column::JournalEntryId.in_subquery(posted))
        .all(db).await.map_err(db_err)?;
    Ok(moved(&lines, ledger).round_dp(2))
}
