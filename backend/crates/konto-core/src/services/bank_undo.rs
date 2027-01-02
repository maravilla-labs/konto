//! Takes back what matching or ignoring a bank transaction did.
use chrono::Utc;
use konto_common::enums::{BankTransactionStatus, ExpenseStatus, InvoiceStatus};
use konto_common::error::AppError;
use konto_db::entities::{bank_match, bank_transaction, expense, invoice, invoice_payment};
use konto_db::repository::bank_match_repo::BankMatchRepo;
use konto_db::repository::bank_transaction_repo::BankTransactionRepo;
use konto_db::repository::expense_repo::ExpenseRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::expense_difference;
use super::bank_match_payout;
use super::bank_reconciliation_service::{claim, db_err};
use super::expense_service::ExpenseService;
use super::invoice_payments;
use super::invoice_service::InvoiceService;
use super::journal_service::JournalService;

pub struct Undone {
    pub transaction: bank_transaction::Model,
    /// The entries that were reversed now.
    pub reversed_entries: Vec<String>,
}

fn unclear() -> AppError {
    AppError::Refused {
        code: "bank_undo_unclear",
        message: "Nothing was undone: this transaction was matched with an earlier version, and Konto cannot tell for \
                  sure which journal entry belongs to it. Reverse the payment in the journal and book it correctly."
            .into(),
    }
}

/// Undo a match, a booking or an ignored transaction, all of it or nothing. The
/// journal keeps the entries: they are reversed.
pub async fn undo(
    db: &DatabaseConnection,
    transaction_id: &str,
    user_id: &str,
    may_change_payroll: bool,
) -> Result<Undone, AppError> {
    let _matching = super::settling_lock::lock_matching().await;
    let _settling = super::settling_lock::lock_settling().await;
    let txn = db.begin().await.map_err(db_err)?;
    let tx = claim(&txn, transaction_id).await?;
    if tx.status == BankTransactionStatus::Unmatched.as_str() {
        return Err(AppError::Validation("There is nothing to undo: this transaction is not matched.".into()));
    }
    let mut reversed_entries = Vec::new();
    if tx.status == BankTransactionStatus::Matched.as_str() {
        let remembered = BankMatchRepo::find_by_transactions(&txn, vec![tx.id.clone()]).await.map_err(db_err)?;
        let matches = if remembered.is_empty() { vec![earlier(&txn, &tx).await?] } else { remembered };
        for found in &matches {
            if found.kind == "payout" && !may_change_payroll {
                return Err(bank_match_payout::not_allowed());
            }
            if found.kind != "entry" && let Some(entry) = &found.journal_entry_id {
                reversed_entries.extend(reverse(&txn, entry, user_id).await?);
            }
            for entry in reopen(&txn, found).await? {
                reversed_entries.extend(reverse(&txn, &entry, user_id).await?);
            }
        }
        bank_match::Entity::update_many()
            .col_expr(bank_match::Column::UndoneAt, sea_query::Expr::value(Utc::now().naive_utc()))
            .filter(bank_match::Column::BankTransactionId.eq(&tx.id))
            .filter(bank_match::Column::UndoneAt.is_null())
            .exec(&txn)
            .await
            .map_err(db_err)?;
    }
    let mut model: bank_transaction::ActiveModel = tx.into();
    model.status = Set(BankTransactionStatus::Unmatched.to_string());
    model.matched_invoice_id = Set(None);
    model.matched_expense_id = Set(None);
    model.matched_journal_entry_id = Set(None);
    let transaction = BankTransactionRepo::update(&txn, model).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)?;
    tracing::info!(transaction_id = %transaction_id, action = "unmatched", "Bank transaction match undone");
    Ok(Undone { transaction, reversed_entries })
}

/// `None` if somebody reversed the entry in the journal before.
async fn reverse(db: &(impl ConnectionTrait + TransactionTrait), entry_id: &str, user_id: &str) -> Result<Option<String>, AppError> {
    let (entry, _) = JournalService::get_by_id(db, entry_id).await?;
    if !super::journal_reversal::in_effect(db, &entry).await? {
        return Ok(None);
    }
    match JournalService::reverse_entry(db, entry_id, user_id).await {
        Ok(_) => Ok(Some(entry.id)),
        Err(AppError::Validation(reason)) => Err(AppError::Refused {
            code: "bank_undo_period",
            message: format!(
                "Nothing was undone, because the journal entry of {} cannot be reversed: {reason}. Correct it with a new \
                 journal entry in the current year.",
                entry.date
            ),
        }),
        Err(other) => Err(other),
    }
}

/// Opens again what the match had paid.
async fn reopen(db: &impl ConnectionTrait, found: &bank_match::Model) -> Result<Vec<String>, AppError> {
    let target = found.target_id.as_deref().unwrap_or_default();
    match found.kind.as_str() {
        "invoice" => {
            let mut fee_only = false;
            if let Some(payment) = &found.payment_id {
                let row = invoice_payment::Entity::find_by_id(payment).one(db).await.map_err(db_err)?;
                fee_only = row.is_some_and(|p| p.amount.is_zero() && !p.fee_amount.is_zero());
                invoice_payment::Entity::delete_by_id(payment).exec(db).await.map_err(db_err)?;
            }
            let inv = InvoiceService::get_invoice_model(db, target).await?;
            if !fee_only {
                invoice_payments::settle(db, inv, None).await?;
            }
        }
        // The payment of a difference: the expense stays paid.
        "expense" if found.payment_id.is_some() => {
            expense_difference::forget(db, found.payment_id.as_deref().unwrap_or_default()).await?;
        }
        "expense" => {
            let added = expense_difference::take_back_payment(db, target).await?;
            let mut model: expense::ActiveModel = ExpenseService::get_expense_model(db, target).await?.into();
            model.status = Set(ExpenseStatus::Approved.to_string());
            model.payment_account_id = Set(None);
            model.payment_journal_entry_id = Set(None);
            model.updated_at = Set(Utc::now().naive_utc());
            ExpenseRepo::update(db, model).await.map_err(db_err)?;
            return Ok(added);
        }
        "payout" => bank_match_payout::undo(db, target, found.status_before.as_deref().unwrap_or("pending")).await?,
        _ => {}
    }
    Ok(Vec::new())
}

/// What a transaction was matched with before matches were remembered. Only if
/// there is no doubt.
async fn earlier(db: &impl ConnectionTrait, tx: &bank_transaction::Model) -> Result<bank_match::Model, AppError> {
    use bank_transaction::Column as Tx;
    let others = |column: Tx, id: &str| {
        bank_transaction::Entity::find().filter(column.eq(id)).filter(Tx::Status.eq("matched")).count(db)
    };
    let (kind, target_id, entry_id) = if let Some(entry) = &tx.matched_journal_entry_id {
        ("account", None, Some(entry.clone()))
    } else if let Some(id) = &tx.matched_invoice_id {
        let inv: invoice::Model = InvoiceService::get_invoice_model(db, id).await?;
        let payments = invoice_payments::amount_paid(db, id).await?;
        if inv.status != InvoiceStatus::Paid.as_str() || payments > Decimal::ZERO
            || others(Tx::MatchedInvoiceId, id).await.map_err(db_err)? != 1
        {
            return Err(unclear());
        }
        ("invoice", Some(id.clone()), inv.payment_journal_entry_id)
    } else if let Some(id) = &tx.matched_expense_id {
        let exp: expense::Model = ExpenseService::get_expense_model(db, id).await?;
        if exp.status != ExpenseStatus::Paid.as_str() || others(Tx::MatchedExpenseId, id).await.map_err(db_err)? != 1 {
            return Err(unclear());
        }
        ("expense", Some(id.clone()), exp.payment_journal_entry_id)
    } else {
        return Err(unclear());
    };
    let entry_id = entry_id.ok_or_else(unclear)?;
    let (entry, _) = JournalService::get_by_id(db, &entry_id).await.map_err(|_| unclear())?;
    if entry.date != tx.transaction_date {
        return Err(unclear());
    }
    Ok(bank_match::Model {
        id: String::new(),
        bank_transaction_id: tx.id.clone(),
        kind: kind.into(),
        target_id,
        amount: tx.amount,
        journal_entry_id: Some(entry_id),
        payment_id: None,
        status_before: None,
        created_at: tx.created_at,
        undone_at: None,
    })
}
