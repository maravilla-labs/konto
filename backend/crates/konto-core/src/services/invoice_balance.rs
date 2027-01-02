//! What an invoice still has open: payments and credit notes lower the invoice,
//! reminder fees are an open item of their own beside it.

use konto_common::enums::InvoiceStatus;
use konto_common::error::AppError;
use konto_db::repository::invoice_repo::InvoiceRepo;
use konto_db::entities::{credit_note, dunning_entry, invoice, invoice_payment};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;

use super::exchange_rate_service::ExchangeRateService;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Amounts of the invoice are in its currency, fees in the company's.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Balance {
    pub total: Decimal,
    pub paid: Decimal,
    pub credited: Decimal,
    pub open: Decimal,
    /// Paid or credited beyond the total: the customer's money.
    pub customer_credit: Decimal,
    pub fee_charged: Decimal,
    pub fee_paid: Decimal,
    pub fee_waived: Decimal,
    pub fee_open: Decimal,
    /// Old fees nobody has decided about; in none of the other figures.
    pub fee_unchecked: Decimal,
}

/// A credit note for an invoice is in that invoice's currency unless it names one.
pub(super) async fn currency_of(
    db: &DatabaseConnection,
    invoice_id: Option<&str>,
    given: Option<String>,
) -> Result<Option<String>, AppError> {
    let Some(id) = invoice_id else { return Ok(given) };
    let invoice = InvoiceRepo::find_by_id(db, id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound("Invoice not found".into()))?;
    Ok(given.or(invoice.currency_id))
}

/// Issued credit notes for this invoice: (all, those not marked as used up).
async fn credited(db: &impl ConnectionTrait, inv: &invoice::Model) -> Result<(Decimal, Decimal), AppError> {
    let notes = credit_note::Entity::find()
        .filter(credit_note::Column::InvoiceId.eq(&inv.id))
        .filter(credit_note::Column::Status.is_in(["issued", "applied"]))
        .all(db)
        .await
        .map_err(db_err)?;
    // No currency means the company's, on either side.
    let base = ExchangeRateService::base_currency(db).await?.id;
    let of = |id: &Option<String>| id.clone().unwrap_or_else(|| base.clone());
    let notes: Vec<_> = notes.into_iter().filter(|n| of(&n.currency_id) == of(&inv.currency_id)).collect();
    let all = notes.iter().map(|n| n.total).sum::<Decimal>().round_dp(2);
    let used = notes.iter().filter(|n| n.status == "applied").map(|n| n.total).sum::<Decimal>().round_dp(2);
    Ok((all, used))
}

pub async fn balance(db: &impl ConnectionTrait, inv: &invoice::Model) -> Result<Balance, AppError> {
    let payments = invoice_payment::Entity::find()
        .filter(invoice_payment::Column::InvoiceId.eq(&inv.id))
        .all(db)
        .await
        .map_err(db_err)?;
    let paid = payments.iter().map(|p| p.amount).sum::<Decimal>().round_dp(2);
    let fee_paid = payments.iter().map(|p| p.fee_amount).sum::<Decimal>().round_dp(2);
    let entries = dunning_entry::Entity::find()
        .filter(dunning_entry::Column::InvoiceId.eq(&inv.id))
        .filter(dunning_entry::Column::JournalEntryId.is_not_null())
        .all(db)
        .await
        .map_err(db_err)?;
    let fee_unchecked = entries.iter()
        .filter(|e| e.fee_check.as_deref() == Some(super::reminder_fee_old::CHECK))
        .map(|e| e.fee_amount - e.waived_amount)
        .sum::<Decimal>()
        .round_dp(2);
    let entries: Vec<_> = entries.into_iter().filter(|e| e.fee_check.is_none()).collect();
    let fee_charged = entries.iter().map(|e| e.fee_amount).sum::<Decimal>().round_dp(2);
    let fee_waived = entries.iter().map(|e| e.waived_amount).sum::<Decimal>().round_dp(2);
    let (credited, used) = credited(db, inv).await?;
    let gone = matches!(inv.status.as_str(), "draft" | "cancelled");
    // Marked as paid without recorded payments, as older versions and imports did.
    let settled = inv.status == InvoiceStatus::Paid.as_str();
    let over = (paid + credited - inv.total).max(Decimal::ZERO);
    Ok(Balance {
        total: inv.total,
        paid,
        credited,
        open: if gone || settled { Decimal::ZERO } else { (inv.total - paid - credited).round_dp(2).max(Decimal::ZERO) },
        customer_credit: (over - used).max(Decimal::ZERO),
        fee_charged,
        fee_paid,
        fee_waived,
        fee_unchecked,
        fee_open: if gone { Decimal::ZERO } else { (fee_charged - fee_waived - fee_paid).round_dp(2).max(Decimal::ZERO) },
    })
}
