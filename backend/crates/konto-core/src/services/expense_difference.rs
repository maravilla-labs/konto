//! A corrected, paid expense can leave a difference: still to pay, or to get back.

use chrono::{NaiveDate, Utc};
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_db::entities::{expense, expense_correction};
use rust_decimal::Decimal;
use sea_orm::*;
use uuid::Uuid;

use super::expense_booking;
use super::expense_foreign;
use super::journal_service::JournalService;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub async fn history(db: &impl ConnectionTrait, expense_id: &str) -> Result<Vec<expense_correction::Model>, AppError> {
    expense_correction::Entity::find()
        .filter(expense_correction::Column::ExpenseId.eq(expense_id))
        .order_by_asc(expense_correction::Column::CreatedAt)
        .all(db)
        .await
        .map_err(db_err)
}

/// What is open: in the expense's currency and in the ledger currency.
pub async fn open(db: &impl ConnectionTrait, expense_id: &str) -> Result<(Decimal, Decimal), AppError> {
    let rows = history(db, expense_id).await?;
    let sum = |value: fn(&expense_correction::Model) -> Decimal| rows.iter().map(value).sum::<Decimal>().round_dp(2);
    Ok((sum(|r| r.open_amount), sum(|r| r.open_base)))
}

/// Paid expenses with a difference, and what it is.
pub async fn all_open(db: &impl ConnectionTrait) -> Result<Vec<(expense::Model, Decimal, Decimal)>, AppError> {
    let paid = expense::Entity::find()
        .filter(expense::Column::Status.eq(ExpenseStatus::Paid.as_str()))
        .order_by_asc(expense::Column::ExpenseDate)
        .all(db)
        .await
        .map_err(db_err)?;
    let mut found = Vec::new();
    for exp in paid {
        let (amount, base) = open(db, &exp.id).await?;
        if !amount.is_zero() {
            found.push((exp, amount, base));
        }
    }
    Ok(found)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn record(
    db: &impl ConnectionTrait,
    expense_id: &str,
    kind: &str,
    user_id: &str,
    values: (Option<String>, Option<String>),
    open: (Decimal, Decimal),
    journal_entry_id: Option<String>,
) -> Result<String, AppError> {
    let id = Uuid::new_v4().to_string();
    expense_correction::ActiveModel {
        id: Set(id.clone()),
        expense_id: Set(expense_id.to_string()),
        kind: Set(kind.to_string()),
        user_id: Set(Some(user_id.to_string())),
        old_values: Set(values.0),
        new_values: Set(values.1),
        open_amount: Set(open.0),
        open_base: Set(open.1),
        journal_entry_id: Set(journal_entry_id),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await
    .map_err(db_err)?;
    Ok(id)
}

/// Pays the difference, or takes in what the supplier pays back. Returns the id
/// of the history row and the journal entry.
pub(super) async fn settle(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
    account_id: &str,
    date: NaiveDate,
    actual_base_amount: Option<Decimal>,
    seen: Option<Decimal>,
    user_id: &str,
) -> Result<(String, String), AppError> {
    super::journal_reversal::ensure_booked(db, exp.journal_entry_id.as_deref()).await?;
    let (amount, base) = open(db, &exp.id).await?;
    if amount.is_zero() {
        return Err(AppError::Validation("Only approved expenses can be paid".into()));
    }
    let lines = expense_booking::difference_lines(db, exp, account_id, base, actual_base_amount).await?;
    let number = exp.expense_number.as_deref().unwrap_or(&exp.id);
    // A negative difference is money coming back.
    let leaving = expense_foreign::leaving(db, exp, account_id, amount, seen.map(|s| if base < Decimal::ZERO { -s } else { s })).await?;
    let (entry, made) = JournalService::create(
        db, date, &format!("Difference for {number}"), Some(format!("PAY-{number}")), None, None,
        Some(user_id.to_string()), lines,
    )
    .await?;
    if let Some(leaving) = leaving {
        expense_foreign::note(db, &made, account_id, -leaving).await?;
    }
    JournalService::post_entry(db, &entry.id).await?;
    let entry = entry.id;
    let row = record(db, &exp.id, "settled", user_id, (None, None), (-amount, -base), Some(entry.clone())).await?;
    Ok((row, entry))
}

/// For undoing a bank match of a difference payment; the entry is reversed by the caller.
pub(super) async fn forget(db: &impl ConnectionTrait, row_id: &str) -> Result<(), AppError> {
    expense_correction::Entity::delete_by_id(row_id).exec(db).await.map_err(db_err)?;
    Ok(())
}

/// The payment of an expense is taken back: what corrections added to it goes too.
/// Returns the entries to reverse.
pub(super) async fn take_back_payment(db: &impl ConnectionTrait, expense_id: &str) -> Result<Vec<String>, AppError> {
    let rows = history(db, expense_id).await?;
    if rows.iter().any(|r| r.kind == "settled") {
        return Err(AppError::Validation("Undo the payment of the difference of this expense first.".into()));
    }
    expense_correction::Entity::update_many()
        .col_expr(expense_correction::Column::OpenAmount, sea_query::Expr::value(0.0))
        .col_expr(expense_correction::Column::OpenBase, sea_query::Expr::value(0.0))
        .col_expr(expense_correction::Column::JournalEntryId, sea_query::Expr::value(Option::<String>::None))
        .filter(expense_correction::Column::ExpenseId.eq(expense_id))
        .exec(db)
        .await
        .map_err(db_err)?;
    Ok(rows.into_iter().filter(|r| r.kind == "corrected").filter_map(|r| r.journal_entry_id).collect())
}
