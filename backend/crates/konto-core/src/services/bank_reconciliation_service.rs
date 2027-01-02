//! Matches bank transactions with what they paid. Every match is remembered
//! (`bank_matches`), so that exactly what it did can be undone.
use chrono::Utc;
use konto_common::enums::BankTransactionStatus;
use konto_common::error::AppError;
use konto_db::entities::{bank_account, bank_match, bank_transaction, currency};
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::bank_transaction_repo::BankTransactionRepo;
use rust_decimal::Decimal;
use sea_orm::*;
use uuid::Uuid;

use super::bank_match_targets::Booked;
use super::document_rate;
use super::exchange_rate_service::ExchangeRateService;
use super::journal_service::{JournalLineInput, JournalService};
pub use super::bank_undo::{undo, Undone};

pub struct BankReconciliationService;

/// What a transaction, or a part of it, pays.
#[derive(Debug, Clone, Default)]
pub struct Part {
    /// invoice, expense, payout, payroll_run, account or entry
    pub kind: String,
    pub target_id: String,
    /// Positive, in the currency of the bank account. Without it: what is open,
    /// or for an account the rest of the transaction.
    pub amount: Option<Decimal>,
    /// For an invoice in another currency than the bank account: how much of it
    /// this payment settles, in the invoice's currency. Without it: all of it.
    pub settles: Option<Decimal>,
}

#[derive(Debug, Clone, Default)]
pub struct MatchRequest {
    pub parts: Vec<Part>,
    /// Books what is left over or missing, such as bank fees, to this account.
    pub difference_account_id: Option<String>,
    /// Whether the caller may change payouts of salaries.
    pub may_change_payroll: bool,
}

/// What a match needs to know about its transaction.
pub(super) struct Context<'a> {
    pub db: &'a DatabaseTransaction,
    pub tx: bank_transaction::Model,
    pub bank: bank_account::Model,
    /// The account of the ledger behind the bank account.
    pub ledger: String,
    pub base: currency::Model,
    /// Ledger units per unit of the bank account's currency.
    pub rate: Option<Decimal>,
    pub rate_missing: Option<String>,
    pub user: &'a str,
}

pub(super) fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Loads a transaction and holds the database for writing from here on, so that
/// nothing changes between reading and booking.
pub(super) async fn claim(
    db: &DatabaseTransaction,
    transaction_id: &str,
) -> Result<bank_transaction::Model, AppError> {
    use bank_transaction::Column;
    bank_transaction::Entity::update_many()
        .col_expr(Column::Status, sea_query::Expr::col(Column::Status).into())
        .filter(Column::Id.eq(transaction_id))
        .exec(db)
        .await
        .map_err(db_err)?;
    BankTransactionRepo::find_by_id(db, transaction_id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::NotFound("Transaction not found".into()))
}

fn require_unmatched(tx: &bank_transaction::Model) -> Result<(), AppError> {
    if tx.status == BankTransactionStatus::Unmatched.as_str() {
        return Ok(());
    }
    Err(AppError::Validation("Transaction is already matched or ignored. Undo that first.".into()))
}

impl<'a> Context<'a> {
    async fn load(
        db: &'a DatabaseTransaction,
        transaction_id: &str,
        user: &'a str,
    ) -> Result<Self, AppError> {
        let tx = claim(db, transaction_id).await?;
        require_unmatched(&tx)?;
        if tx.amount.is_zero() {
            return Err(AppError::Validation("There is nothing to book for an amount of 0. Ignore this transaction.".into()));
        }
        let bank = BankAccountRepo::find_by_id(db, &tx.bank_account_id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Bank account not found".into()))?;
        let ledger = bank.account_id.clone().ok_or_else(|| AppError::Refused {
            code: "bank_no_ledger_account",
            message: "Bank account has no linked ledger account. Choose one in the settings of the bank account.".into(),
        })?;
        let base = ExchangeRateService::base_currency(db).await?;
        // Missing only matters when something has to be converted with it.
        let mut rate = None;
        let mut rate_missing = None;
        if let Some(found) = document_rate::stored(db, bank.currency_id.as_deref(), tx.transaction_date).await? {
            match &found.usable {
                Some(usable) => rate = Some(usable.rate),
                None => rate_missing = Some(found.missing(tx.transaction_date).to_string()),
            }
        }
        Ok(Self { db, tx, bank, ledger, base, rate, rate_missing, user })
    }

    pub fn incoming(&self) -> bool {
        self.tx.amount > Decimal::ZERO
    }

    /// A positive amount with the sign of the transaction.
    pub fn signed(&self, amount: Decimal) -> Decimal {
        if self.incoming() { amount } else { -amount }
    }

    /// In the books currency. Refused when there is no rate for the account's.
    pub fn in_base(&self, amount: Decimal) -> Result<Decimal, AppError> {
        if let Some(message) = &self.rate_missing {
            return Err(AppError::Refused { code: "rate_missing", message: message.clone() });
        }
        // Without a rate and without a message it is the books currency.
        Ok((amount * self.rate.unwrap_or(Decimal::ONE)).round_dp(2))
    }

    /// Books an amount between the bank and another account and posts it. A
    /// positive amount came in.
    pub async fn book(&self, amount: Decimal, other: &str, text: &str) -> Result<String, AppError> {
        if other == self.ledger {
            return Err(AppError::Validation("Choose another account than the one of the bank itself.".into()));
        }
        let value = self.in_base(amount.abs())?;
        let (debit, credit) = if amount > Decimal::ZERO { (self.ledger.as_str(), other) } else { (other, self.ledger.as_str()) };
        let line = |account: &str, debit: Decimal, credit: Decimal| JournalLineInput {
            account_id: account.to_string(),
            debit_amount: debit,
            credit_amount: credit,
            description: Some(text.to_string()),
            vat_rate_id: None,
        };
        let lines = vec![line(debit, value, Decimal::ZERO), line(credit, Decimal::ZERO, value)];
        let currency_id = self.rate.and(self.bank.currency_id.clone());
        let (entry, _) = JournalService::create(
            self.db, self.tx.transaction_date, &format!("Bank: {text}"), self.tx.bank_reference.clone(),
            currency_id, self.rate, Some(self.user.to_string()), lines,
        )
        .await?;
        JournalService::post_entry(self.db, &entry.id).await?;
        Ok(entry.id)
    }

    pub fn text(&self) -> String {
        let own = [Some(&self.tx.description), self.tx.counterparty_name.as_ref(), self.tx.reference.as_ref()];
        own.into_iter().flatten().find(|t| !t.is_empty()).cloned().unwrap_or_else(|| "Transaction".into())
    }

    async fn remember(&self, booked: &Booked) -> Result<(), AppError> {
        bank_match::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            bank_transaction_id: Set(self.tx.id.clone()),
            kind: Set(booked.kind.into()),
            target_id: Set(Some(booked.target_id.clone())),
            amount: Set(booked.amount),
            journal_entry_id: Set(booked.entry_id.clone()),
            payment_id: Set(booked.payment_id.clone()),
            status_before: Set(booked.status_before.clone()),
            created_at: Set(Utc::now().naive_utc()),
            undone_at: Set(None),
        }
        .insert(self.db)
        .await
        .map_err(db_err)?;
        Ok(())
    }
}

impl BankReconciliationService {
    /// Match a transaction and book what is needed, all of it or nothing.
    pub async fn match_transaction(
        db: &DatabaseConnection,
        transaction_id: &str,
        request: &MatchRequest,
        user_id: &str,
    ) -> Result<bank_transaction::Model, AppError> {
        let _matching = super::settling_lock::lock_matching().await;
        let _settling = super::settling_lock::lock_settling().await;
        // Before the transaction: this may ask for the official rate.
        if let Some(tx) = BankTransactionRepo::find_by_id(db, transaction_id).await.map_err(db_err)? {
            if let Some(bank) = BankAccountRepo::find_by_id(db, &tx.bank_account_id).await.map_err(db_err)? {
                document_rate::ensure(db, bank.currency_id.as_deref(), tx.transaction_date).await?;
            }
        }
        let txn = db.begin().await.map_err(db_err)?;
        let context = Context::load(&txn, transaction_id, user_id).await?;
        let done = context.settle(request).await?;
        txn.commit().await.map_err(db_err)?;
        tracing::info!(transaction_id = %transaction_id, action = "matched", "Bank transaction matched");
        Ok(done)
    }

    /// Match a whole transaction with one thing.
    pub async fn manual_match(
        db: &DatabaseConnection,
        transaction_id: &str,
        target_type: &str,
        target_id: &str,
        user_id: &str,
    ) -> Result<bank_transaction::Model, AppError> {
        let part = Part { kind: target_type.into(), target_id: target_id.into(), ..Part::default() };
        let request = MatchRequest { parts: vec![part], ..MatchRequest::default() };
        Self::match_transaction(db, transaction_id, &request, user_id).await
    }

    /// Mark a transaction as ignored.
    pub async fn ignore(
        db: &DatabaseConnection,
        transaction_id: &str,
    ) -> Result<bank_transaction::Model, AppError> {
        let _matching = super::settling_lock::lock_matching().await;
        let tx = BankTransactionRepo::find_by_id(db, transaction_id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Transaction not found".into()))?;
        require_unmatched(&tx)?;
        let mut model: bank_transaction::ActiveModel = tx.into();
        model.status = Set(BankTransactionStatus::Ignored.to_string());
        BankTransactionRepo::update(db, model).await.map_err(db_err)
    }
}

impl Context<'_> {
    async fn settle(&self, request: &MatchRequest) -> Result<bank_transaction::Model, AppError> {
        let mut parts = self.expand(&request.parts, request.may_change_payroll).await?;
        if parts.is_empty() {
            return Err(AppError::Validation("Say what this transaction is matched with.".into()));
        }
        let whole = self.tx.amount.abs();
        // An account takes what the others leave.
        parts.sort_by_key(|p| p.kind == "account");
        let alone = parts.len() == 1 && request.difference_account_id.is_none();

        let mut done: Vec<Booked> = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            if part.amount.is_some_and(|a| a <= Decimal::ZERO || a != a.round_dp(2)) {
                return Err(AppError::Validation("The amount of each part must be positive, with two decimals.".into()));
            }
            let paid = done.iter().map(|b| b.amount).sum::<Decimal>().abs();
            let later: Decimal = parts[i + 1..].iter().filter_map(|p| p.amount).sum();
            done.push(self.pay(part, whole - paid - later, alone).await?);
        }
        let left = self.tx.amount - done.iter().map(|b| b.amount).sum::<Decimal>();
        if !left.is_zero() {
            let Some(account) = &request.difference_account_id else {
                return Err(AppError::Refused {
                    code: "bank_difference",
                    message: format!(
                        "Nothing was booked: the bank transaction is over {whole:.2}, but what it is matched with comes to \
                         {:.2}. Add what else it pays, or choose an account for the difference of {:.2}, such as bank fees.",
                        (self.tx.amount - left).abs(), left.abs()
                    ),
                });
            };
            let entry_id = self.book(left, account, &format!("Difference, {}", self.text())).await?;
            done.push(Booked { kind: "difference", target_id: account.clone(), amount: left, entry_id: Some(entry_id), ..Booked::default() });
        }

        let first = |kind: &str| done.iter().find(|b| b.kind == kind);
        let mut model: bank_transaction::ActiveModel = self.tx.clone().into();
        model.status = Set(BankTransactionStatus::Matched.to_string());
        model.matched_invoice_id = Set(first("invoice").map(|b| b.target_id.clone()));
        model.matched_expense_id = Set(first("expense").map(|b| b.target_id.clone()));
        model.matched_journal_entry_id = Set(first("account").or(first("entry")).and_then(|b| b.entry_id.clone()));
        for booked in &done {
            self.remember(booked).await?;
        }
        BankTransactionRepo::update(self.db, model).await.map_err(db_err)
    }
}

/// Which of two accounts is not the one of the bank. Money that came in is a
/// debit of the bank's account, money that went out a credit.
pub async fn other_account(
    db: &DatabaseConnection,
    transaction_id: &str,
    debit_account_id: &str,
    credit_account_id: &str,
) -> Result<String, AppError> {
    let tx = BankTransactionRepo::find_by_id(db, transaction_id).await.map_err(db_err)?
        .ok_or_else(|| AppError::NotFound("Transaction not found".into()))?;
    let bank = BankAccountRepo::find_by_id(db, &tx.bank_account_id).await.map_err(db_err)?;
    let ledger = bank.and_then(|b| b.account_id).unwrap_or_default();
    let (own, other) = if tx.amount > Decimal::ZERO {
        (debit_account_id, credit_account_id)
    } else {
        (credit_account_id, debit_account_id)
    };
    if own != ledger {
        return Err(AppError::Validation(
            "Nothing was booked: money that came in is a debit of the bank's ledger account, money that went out a \
             credit of it."
                .into(),
        ));
    }
    Ok(other.to_string())
}
