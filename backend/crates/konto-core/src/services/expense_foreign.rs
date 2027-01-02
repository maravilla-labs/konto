//! What a foreign-currency account holds is counted from the foreign amounts on
//! its journal lines. Paying an expense from one notes the amount there.

use konto_common::error::AppError;
use konto_db::entities::{expense, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;

use super::exchange_rate_service::ExchangeRateService;
use super::expense_booking;
use super::expense_difference;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// What leaves the account in its own currency, when Konto can know it: the
/// account is a foreign one, and it is in the expense's currency (`billed`) or
/// a bank statement said how much it was (`seen`).
pub(super) async fn leaving(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
    account_id: &str,
    billed: Decimal,
    seen: Option<Decimal>,
) -> Result<Option<Decimal>, AppError> {
    let base = ExchangeRateService::base_currency(db).await?.id;
    let currency = expense_booking::account_currency(db, account_id, &base).await?;
    Ok(match currency {
        c if c == base => None,
        c if c == exp.currency_id => Some(billed),
        _ => seen,
    })
}

/// Notes on the account's line of a draft entry by how much the account changed
/// in its own currency; positive when money came in.
pub(super) async fn note(
    db: &impl ConnectionTrait,
    lines: &[journal_line::Model],
    account_id: &str,
    change: Decimal,
) -> Result<(), AppError> {
    let Some(line) = lines.iter().find(|l| l.account_id == account_id) else { return Ok(()) };
    let debit = line.debit_amount > Decimal::ZERO;
    let mut model: journal_line::ActiveModel = line.clone().into();
    // Counted with the side of the line, so the sign is turned to match it.
    model.currency_amount = Set(Some(if debit { change } else { -change }));
    model.base_currency_amount = Set(Some(if debit { line.debit_amount } else { line.credit_amount }));
    model.update(db).await.map_err(db_err)?;
    Ok(())
}

/// What the payment of an expense and everything booked to put it right have
/// taken from the account: in the books currency, and in the account's own if
/// the payment noted it.
pub(super) async fn paid(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
    account_id: &str,
) -> Result<(Decimal, Option<Decimal>), AppError> {
    let first = exp.payment_journal_entry_id.clone();
    let later = expense_difference::history(db, &exp.id).await?.into_iter().filter_map(|r| r.journal_entry_id);
    let entries: Vec<String> = first.iter().cloned().chain(later).collect();
    let lines = journal_line::Entity::find()
        .filter(journal_line::Column::JournalEntryId.is_in(entries))
        .filter(journal_line::Column::AccountId.eq(account_id))
        .all(db)
        .await
        .map_err(db_err)?;
    let noted = lines.iter().any(|l| Some(&l.journal_entry_id) == first.as_ref() && l.currency_amount.is_some());
    let base = lines.iter().map(|l| l.credit_amount - l.debit_amount).sum();
    let foreign = lines
        .iter()
        .filter_map(|l| l.currency_amount.map(|a| if l.debit_amount > Decimal::ZERO { -a } else { a }))
        .sum::<Decimal>();
    Ok((base, noted.then_some(foreign.round_dp(2))))
}
