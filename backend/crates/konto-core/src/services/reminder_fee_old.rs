//! Reminder fees from before payments said what they settled. Until a person has
//! decided, they are not open, not waived with others and in no reminder.

use konto_common::error::AppError;
use konto_db::entities::{contact, dunning_entry, invoice};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::{Deserialize, Serialize};

use super::reminder_fee;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub(super) const CHECK: &str = "check";
const PAID: &str = "paid";

#[derive(Serialize)]
pub struct OldFee {
    pub entry_id: String,
    pub invoice_id: String,
    pub invoice_number: Option<String>,
    pub invoice_status: String,
    pub contact_name: String,
    pub sent_at: chrono::NaiveDateTime,
    pub fee_amount: Decimal,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Paid together with the invoice: nothing is booked.
    Paid,
    /// Still owed.
    Open,
    /// Given up and booked back.
    Waive,
}

pub async fn list(db: &DatabaseConnection) -> Result<Vec<OldFee>, AppError> {
    let entries = dunning_entry::Entity::find()
        .filter(dunning_entry::Column::FeeCheck.eq(CHECK))
        .order_by_asc(dunning_entry::Column::SentAt)
        .all(db)
        .await
        .map_err(db_err)?;
    let mut found = Vec::new();
    for entry in entries {
        let Some(inv) = invoice::Entity::find_by_id(&entry.invoice_id).one(db).await.map_err(db_err)? else {
            continue;
        };
        let contact = contact::Entity::find_by_id(&inv.contact_id).one(db).await.map_err(db_err)?;
        found.push(OldFee {
            entry_id: entry.id,
            invoice_id: inv.id,
            invoice_number: inv.invoice_number,
            invoice_status: inv.status,
            contact_name: contact.map(|c| c.name1).unwrap_or_default(),
            sent_at: entry.sent_at,
            fee_amount: entry.fee_amount,
        });
    }
    Ok(found)
}

pub async fn decide(
    db: &DatabaseConnection,
    entry_id: &str,
    decision: Decision,
    user_id: &str,
) -> Result<(), AppError> {
    let _settling = super::settling_lock::lock_settling().await;
    let txn = db.begin().await.map_err(db_err)?;
    let entry = dunning_entry::Entity::find_by_id(entry_id)
        .one(&txn)
        .await
        .map_err(db_err)?
        .filter(|e| e.fee_check.as_deref() == Some(CHECK))
        .ok_or_else(|| AppError::Validation("This fee is not waiting to be checked.".into()))?;
    let (mark, waived) = match decision {
        Decision::Paid => (Some(PAID.to_string()), entry.waived_amount),
        Decision::Open => (None, entry.waived_amount),
        Decision::Waive => {
            reminder_fee::book_back(&txn, &entry, entry.fee_amount - entry.waived_amount, user_id).await?;
            (None, entry.fee_amount)
        }
    };
    let mut model: dunning_entry::ActiveModel = entry.into();
    model.fee_check = Set(mark);
    model.waived_amount = Set(waived);
    model.update(&txn).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)
}
