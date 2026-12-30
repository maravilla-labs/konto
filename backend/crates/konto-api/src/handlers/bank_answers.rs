//! Bank transactions as the API shows them, with currency codes and matches.
use std::collections::HashMap;

use konto_common::error::AppError;
use konto_core::services::bank_status::BankStatus;
use konto_core::services::bank_suggestions::Suggestion;
use konto_db::entities::{bank_account, bank_transaction, currency};
use konto_db::repository::bank_match_repo::BankMatchRepo;
use sea_orm::{DatabaseConnection, DbErr, EntityTrait};

use crate::dto::bank_transaction::*;

pub(super) struct Answers {
    codes: HashMap<String, String>,
    base: String,
    /// Currency of each bank account.
    accounts: HashMap<String, Option<String>>,
}

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

impl Answers {
    pub async fn load(db: &DatabaseConnection) -> Result<Self, AppError> {
        let currencies = currency::Entity::find().all(db).await.map_err(db_err)?;
        let base = currencies.iter().find(|c| c.is_primary).map(|c| c.code.clone()).unwrap_or_else(|| "CHF".into());
        let accounts = bank_account::Entity::find().all(db).await.map_err(db_err)?;
        Ok(Self {
            codes: currencies.into_iter().map(|c| (c.id, c.code)).collect(),
            base,
            accounts: accounts.into_iter().map(|a| (a.id, a.currency_id)).collect(),
        })
    }

    fn code(&self, currency_id: Option<&String>) -> String {
        currency_id.and_then(|id| self.codes.get(id)).unwrap_or(&self.base).clone()
    }

    pub async fn transactions(
        &self,
        db: &DatabaseConnection,
        transactions: Vec<bank_transaction::Model>,
    ) -> Result<Vec<BankTransactionResponse>, AppError> {
        let mut matches: HashMap<String, Vec<BankMatchResponse>> = HashMap::new();
        // SQLite takes only so many values at once.
        for some in transactions.chunks(500) {
            let ids = some.iter().map(|t| t.id.clone()).collect();
            for found in BankMatchRepo::find_by_transactions(db, ids).await.map_err(db_err)? {
                matches.entry(found.bank_transaction_id).or_default().push(BankMatchResponse {
                    kind: found.kind,
                    target_id: found.target_id,
                    amount: found.amount,
                    journal_entry_id: found.journal_entry_id,
                });
            }
        }
        Ok(transactions.into_iter().map(|t| {
            let of_account = self.accounts.get(&t.bank_account_id).and_then(Option::as_ref);
            let code = self.code(t.currency_id.as_ref().or(of_account));
            let matches = matches.remove(&t.id).unwrap_or_default();
            BankTransactionResponse::new(t, code, matches)
        }).collect())
    }

    pub fn suggestion(&self, s: Suggestion) -> SuggestionResponse {
        SuggestionResponse {
            target_type: s.target_type.into(),
            target_id: s.target_id,
            label: s.label,
            currency: s.open_amount.map(|_| self.code(s.currency_id.as_ref())),
            open_amount: s.open_amount,
            date: s.date.map(|d| d.to_string()),
            reasons: s.reasons.iter().map(|r| r.as_str().to_string()).collect(),
            certain: s.certain,
        }
    }

    pub fn status(&self, s: BankStatus) -> BankStatusResponse {
        BankStatusResponse {
            currency: self.code(s.bank_account.currency_id.as_ref()),
            bank_account_id: s.bank_account.id,
            bank_account_name: s.bank_account.name,
            iban: s.bank_account.iban,
            ledger_account_id: s.bank_account.account_id,
            unmatched_count: s.unmatched_count,
            unmatched_sum: s.unmatched_sum,
            ignored_count: s.ignored_count,
            as_of: s.as_of.map(|d| d.to_string()),
            bank_balance: s.bank_balance,
            ledger_balance: s.ledger_balance,
            difference: s.difference,
        }
    }
}

impl From<BankTransactionResponse> for BankTransactionRow {
    fn from(t: BankTransactionResponse) -> Self {
        Self {
            transaction_date: t.transaction_date,
            value_date: t.value_date,
            amount: t.amount,
            currency: t.currency,
            description: t.description,
            counterparty_name: t.counterparty_name,
            counterparty_iban: t.counterparty_iban,
            reference: t.reference,
            bank_reference: t.bank_reference,
            status: t.status,
        }
    }
}
