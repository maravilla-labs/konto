//! Reversing a posted entry.

use chrono::Utc;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{journal_entry, journal_line};
use konto_db::repository::journal_repo::JournalRepo;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter, Set};

use super::books_service;
use super::journal_service::{JournalLineInput, JournalService};

impl JournalService {
    pub async fn reverse_entry(
        db: &DatabaseConnection,
        id: &str,
        user_id: &str,
    ) -> Result<(journal_entry::Model, Vec<journal_line::Model>), AppError> {
        let entry = JournalRepo::find_entry_by_id(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Journal entry not found".to_string()))?;

        if entry.status != JournalStatus::Posted.as_str() {
            return Err(AppError::Validation(format!(
                "Cannot reverse entry with status '{}'",
                entry.status
            )));
        }

        // German books keep both entries in the reports, so nothing reported
        // changes; the reversal of a locked entry goes into an open day.
        let german = books_service::german_company(db).await?.is_some();
        if german {
            ensure_reversible(db, &entry).await?;
        }
        let date = books_service::open_date(db, entry.date).await?;
        let date = if date == entry.date { date } else { date.max(chrono::Local::now().date_naive()) };

        let original_lines = JournalRepo::find_lines_by_entry(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // Create reversal lines (swap debits/credits)
        let reversal_lines: Vec<JournalLineInput> = original_lines
            .iter()
            .map(|l| JournalLineInput {
                account_id: l.account_id.clone(),
                debit_amount: l.credit_amount,
                credit_amount: l.debit_amount,
                description: l.description.clone(),
                vat_rate_id: l.vat_rate_id.clone(),
            })
            .collect();

        // Create reversal entry
        let rev_desc = format!("Reversal of: {}", entry.description);
        let rev_ref = format!("REV-{}", entry.reference.as_deref().unwrap_or(&entry.id));
        let rev_currency = entry.currency_id.clone();
        let rev_rate = entry.exchange_rate;

        let reversal = Self::create(
            db,
            date,
            &rev_desc,
            Some(rev_ref),
            rev_currency,
            rev_rate,
            Some(user_id.to_string()),
            reversal_lines,
        )
        .await?;

        let (reversal_entry, reversal_lines) = reversal;
        let mut reversal_model: journal_entry::ActiveModel = reversal_entry.into();
        reversal_model.reverses_id = Set(Some(entry.id.clone()));
        tracing::info!(journal_id = %id, action = "reversed", "Journal entry reversed");
        if german {
            let reversal_entry = JournalRepo::update_entry(db, reversal_model)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
            let reversal_entry = Self::post_entry_as(db, &reversal_entry.id, Some(user_id)).await?;
            return Ok((reversal_entry, reversal_lines));
        }

        // The pair cancels out on the same date, so both carry `reversed` and
        // reports (which read `posted`) skip both. Left as a draft, posting the
        // reversal later would subtract the amount a second time.
        let mut original_model: journal_entry::ActiveModel = entry.into();
        original_model.status = Set(JournalStatus::Reversed.to_string());
        original_model.updated_at = Set(Utc::now().naive_utc());
        JournalRepo::update_entry(db, original_model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        reversal_model.status = Set(JournalStatus::Reversed.to_string());
        let reversal_entry = JournalRepo::update_entry(db, reversal_model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        Ok((reversal_entry, reversal_lines))
    }
}

/// An entry is reversed once, and a reversal not at all.
async fn ensure_reversible(db: &DatabaseConnection, entry: &journal_entry::Model) -> Result<(), AppError> {
    let reversals = journal_entry::Entity::find()
        .filter(journal_entry::Column::ReversesId.eq(entry.id.as_str()))
        .count(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    if reversals > 0 || entry.reverses_id.is_some() {
        return Err(AppError::Refused {
            code: "books_reversed",
            message: "This entry has been reversed already or is a reversal. Book a new entry.".into(),
        });
    }
    Ok(())
}
