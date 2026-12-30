//! Amounts and journal lines shared by invoices and credit notes.

use konto_common::error::AppError;
use konto_db::entities::vat_rate;
use rust_decimal::{Decimal, RoundingStrategy};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use super::journal_service::JournalLineInput;

/// Commercial rounding to centimes.
pub(super) fn round(amount: Decimal) -> Decimal {
    amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// VAT on a rounded net amount, rounded as well: the customer pays centimes, so
/// smaller fractions would stay open on the receivable.
pub(super) async fn vat_on(
    db: &DatabaseConnection,
    net: Decimal,
    vat_rate_id: Option<&str>,
) -> Result<Decimal, AppError> {
    let Some(vat) = find_rate(db, vat_rate_id).await? else { return Ok(Decimal::ZERO) };
    Ok(round(net * vat.rate / Decimal::from(100)))
}

async fn find_rate(
    db: &DatabaseConnection,
    id: Option<&str>,
) -> Result<Option<vat_rate::Model>, AppError> {
    let Some(id) = id.filter(|id| !id.is_empty()) else { return Ok(None) };
    let rate = vat_rate::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound(format!("VAT rate {id} not found")))?;
    Ok(Some(rate))
}

/// The revenue account of a line. A rate with its own revenue account replaces
/// the default account and the accounts of other rates, not one chosen by hand.
pub(super) async fn revenue_account(
    db: &DatabaseConnection,
    given: Option<&str>,
    vat_rate_id: Option<&str>,
    default_account: Option<&str>,
) -> Result<Option<String>, AppError> {
    let given = given.filter(|a| !a.is_empty());
    let own = find_rate(db, vat_rate_id).await?.and_then(|r| r.revenue_account_id);
    let Some(own) = own else { return Ok(given.or(default_account).map(str::to_string)) };
    let Some(given) = given.filter(|a| Some(*a) != default_account) else { return Ok(Some(own)) };
    let of_a_rate = vat_rate::Entity::find()
        .filter(vat_rate::Column::RevenueAccountId.eq(given))
        .one(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(Some(if of_a_rate.is_some() { own } else { given.to_string() }))
}

pub(super) struct SalesLine {
    pub account_id: String,
    pub net: Decimal,
    pub description: String,
    pub vat_rate_id: Option<String>,
}

pub(super) enum Direction {
    Invoice,
    CreditNote,
}

/// The VAT of a document by the account it is owed on. Rates without an account
/// of their own book to `default_account`, all in one amount.
pub(super) async fn vat_by_account(
    db: &DatabaseConnection,
    default_account: &str,
    lines: &[SalesLine],
    vat_amount: Decimal,
) -> Result<Vec<(String, Decimal)>, AppError> {
    let mut shares: Vec<(String, Decimal)> = Vec::new();
    for line in lines {
        let Some(rate) = find_rate(db, line.vat_rate_id.as_deref()).await? else { continue };
        let Some(account) = rate.tax_account_id else { continue };
        let vat = round(line.net * rate.rate / Decimal::from(100));
        match shares.iter_mut().find(|(a, _)| *a == account) {
            Some((_, sum)) => *sum += vat,
            None => shares.push((account, vat)),
        }
    }
    let rest = vat_amount - shares.iter().map(|(_, v)| *v).sum::<Decimal>();
    if !rest.is_zero() || shares.is_empty() {
        shares.push((default_account.to_string(), rest));
    }
    Ok(shares)
}

/// The receivable against revenue and VAT, in ledger currency. Negative lines,
/// such as a deduction, are booked on the other side.
pub(super) fn journal_lines(
    direction: Direction,
    receivable: &str,
    vat: Vec<(String, Decimal)>,
    lines: Vec<SalesLine>,
    rate: Option<Decimal>,
) -> Vec<JournalLineInput> {
    let sign = match direction {
        Direction::Invoice => Decimal::ONE,
        Direction::CreditNote => Decimal::NEGATIVE_ONE,
    };
    let rate = rate.unwrap_or(Decimal::ONE);
    let mut credits: Vec<_> = lines
        .into_iter()
        .map(|l| credit(&l.account_id, sign * round(l.net * rate), &l.description, l.vat_rate_id))
        .collect();
    for (account, amount) in vat {
        credits.push(credit(&account, sign * round(amount * rate), "VAT", None));
    }
    // The sum of the rounded lines, so that debit always equals credit.
    let total: Decimal = credits.iter().map(|l| l.credit_amount - l.debit_amount).sum();
    credits.insert(0, credit(receivable, -total, "Accounts receivable", None));
    credits.retain(|l| l.debit_amount != l.credit_amount);
    credits
}

/// A credit, or a debit if the amount is negative.
fn credit(
    account_id: &str,
    amount: Decimal,
    description: &str,
    vat_rate_id: Option<String>,
) -> JournalLineInput {
    JournalLineInput {
        account_id: account_id.to_string(),
        debit_amount: (-amount).max(Decimal::ZERO),
        credit_amount: amount.max(Decimal::ZERO),
        description: Some(description.to_string()),
        vat_rate_id,
    }
}
