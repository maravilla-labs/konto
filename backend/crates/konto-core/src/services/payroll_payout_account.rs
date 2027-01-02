//! The account the wages of an approved run were booked from.

use konto_common::error::AppError;
use konto_db::entities::{journal_entry, payroll_run};
use sea_orm::*;

use super::journal_reversal::in_effect;
use super::journal_service::JournalService;
use super::payroll_run_service::PAYOUT_LINE;

/// From the salary entry of the run. A run that only settles corrections has
/// none, or none with a payment: then from the correction entries booked with it.
pub(super) async fn find(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
) -> Result<Option<String>, AppError> {
    if let Some(id) = run.journal_entry_id.as_deref() {
        let (entry, lines) = JournalService::get_by_id(db, id).await?;
        // A reversed salary entry means the wages are not in the journal.
        if !in_effect(db, &entry).await? {
            return Ok(None);
        }
        if let Some(line) = lines.into_iter().find(|l| l.description.as_deref() == Some(PAYOUT_LINE)) {
            return Ok(Some(line.account_id));
        }
    }
    let corrections = journal_entry::Entity::find()
        .filter(journal_entry::Column::Reference.starts_with("PAYROLL-CORR-"))
        .filter(journal_entry::Column::Date.eq(run.run_date))
        .all(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    for entry in corrections {
        if !in_effect(db, &entry).await? {
            continue;
        }
        let (_, lines) = JournalService::get_by_id(db, &entry.id).await?;
        if let Some(line) = lines.into_iter().find(|l| l.description.as_deref() == Some(PAYOUT_LINE)) {
            return Ok(Some(line.account_id));
        }
    }
    Ok(None)
}
