//! Amounts and journal lines shared by invoices and credit notes.

use konto_common::error::AppError;
use konto_db::entities::vat_rate;
use rust_decimal::{Decimal, RoundingStrategy};
use sea_orm::{DatabaseConnection, EntityTrait};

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
    let Some(id) = vat_rate_id.filter(|id| !id.is_empty()) else { return Ok(Decimal::ZERO) };
    let vat = vat_rate::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound(format!("VAT rate {id} not found")))?;
    Ok(round(net * vat.rate / Decimal::from(100)))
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

/// The receivable against revenue and VAT, in ledger currency. Negative lines,
/// such as a deduction, are booked on the other side.
pub(super) fn journal_lines(
    direction: Direction,
    receivable: &str,
    vat_account: &str,
    lines: Vec<SalesLine>,
    vat_amount: Decimal,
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
    credits.push(credit(vat_account, sign * round(vat_amount * rate), "VAT", None));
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
