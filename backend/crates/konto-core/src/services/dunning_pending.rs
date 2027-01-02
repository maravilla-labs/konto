//! Overdue invoices to look at before a reminder goes out: what is open, what
//! would be sent, and why one is held back.

use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::{bank_transaction, contact, invoice, reminder_confirmation};
use konto_db::repository::dunning_repo::DunningRepo;
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;
use uuid::Uuid;

use super::bank_open_items::plain;
use super::exchange_rate_service::ExchangeRateService;
use super::dunning_service::{reminded, next_level, DunningService};
use super::invoice_balance::{balance, Balance};
use super::qr_bill::{generate_creditor_reference, generate_qrr_reference};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

#[derive(Serialize)]
pub struct Pending {
    pub invoice_id: String,
    pub invoice_number: Option<String>,
    pub contact_name: String,
    pub due_date: chrono::NaiveDate,
    /// Of `open`.
    pub currency: String,
    pub open: Decimal,
    pub fee_open: Decimal,
    /// The level the automatic run would send now, if any.
    pub next_level: Option<i32>,
    /// unmatched_payment or nothing_open
    pub held: Option<&'static str>,
}

/// Money came in that may be for this invoice and is not matched yet, so what
/// is open is not certain.
pub(super) async fn held(
    db: &impl ConnectionTrait,
    inv: &invoice::Model,
    state: &Balance,
) -> Result<Option<&'static str>, AppError> {
    if state.open.is_zero() {
        return Ok(Some("nothing_open"));
    }
    let incoming = bank_transaction::Entity::find()
        .filter(bank_transaction::Column::Status.eq("unmatched"))
        .filter(bank_transaction::Column::Amount.gt(0.0))
        .all(db)
        .await
        .map_err(db_err)?;
    let number = inv.invoice_number.as_deref().map(plain).filter(|n| !n.is_empty());
    let references: Vec<String> = inv.invoice_number.iter()
        .flat_map(|n| [generate_creditor_reference(n), generate_qrr_reference(n)])
        .map(|r| plain(&r))
        .collect();
    let may_be = |tx: &bank_transaction::Model| {
        let amount = tx.amount.round_dp(2);
        amount == state.open
            || amount == state.open + state.fee_open
            || tx.reference.as_deref().is_some_and(|r| references.contains(&plain(r)))
            || number.as_ref().is_some_and(|n| {
                plain(&tx.description).contains(n) || tx.reference.as_deref().is_some_and(|r| plain(r).contains(n))
            })
    };
    Ok(incoming.iter().any(may_be).then_some("unmatched_payment"))
}

pub async fn list(db: &DatabaseConnection) -> Result<Vec<Pending>, AppError> {
    let active = DunningRepo::find_active_levels(db).await.map_err(db_err)?;
    let all = DunningService::list_levels(db).await?;
    let today = chrono::Local::now().date_naive();
    let mut found = Vec::new();
    for inv in DunningService::get_overdue_invoices(db).await? {
        let state = balance(db, &inv).await?;
        let history = DunningRepo::find_entries_by_invoice(db, &inv.id).await.map_err(db_err)?;
        let level = next_level(&active, &reminded(&history, &all), (today - inv.due_date).num_days(), today);
        let contact = contact::Entity::find_by_id(&inv.contact_id).one(db).await.map_err(db_err)?;
        found.push(Pending {
            held: held(db, &inv, &state).await?,
            next_level: level.map(|l| l.level),
            contact_name: contact.map(|c| c.name1).unwrap_or_default(),
            currency: ExchangeRateService::code_of(db, inv.currency_id.as_deref()).await?,
            open: state.open,
            fee_open: state.fee_open,
            invoice_id: inv.id,
            invoice_number: inv.invoice_number,
            due_date: inv.due_date,
        });
    }
    Ok(found)
}

/// Whether somebody has looked at the list once.
pub async fn confirmed(db: &DatabaseConnection) -> Result<bool, AppError> {
    Ok(reminder_confirmation::Entity::find().count(db).await.map_err(db_err)? > 0)
}

pub async fn confirm(db: &DatabaseConnection, user_id: &str) -> Result<(), AppError> {
    reminder_confirmation::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        user_id: Set(Some(user_id.to_string())),
        confirmed_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await
    .map_err(db_err)?;
    Ok(())
}
