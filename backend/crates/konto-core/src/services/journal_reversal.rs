//! Reversing a posted entry. An entry is reversed once: looking, writing and
//! posting happen in one transaction, and the database refuses a second
//! counter-entry. Callers hold the settling lock.

use chrono::Utc;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{journal_entry, journal_line};
use konto_db::repository::journal_repo::JournalRepo;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, DbBackend, DbErr, EntityTrait, PaginatorTrait, QueryFilter, Set,
    Statement, TransactionTrait,
};

use super::books_service;
use super::journal_service::{validate_fiscal_year, JournalLineInput, JournalService};
use super::vat_filing;

type Written = (journal_entry::Model, Vec<journal_line::Model>);

pub(super) fn database(e: DbErr) -> AppError {
    let text = e.to_string();
    let taken = ["vat_prior_corrections.reverses", "journal_one_reversal", "journal_entries.reverses_id"];
    if taken.iter().any(|name| text.contains(name)) {
        return already();
    }
    AppError::Database(text)
}

fn already() -> AppError {
    AppError::Refused {
        code: "books_reversed",
        message: "This entry has been reversed already or is a reversal. Book a new entry.".into(),
    }
}

/// Whether the entry still counts: posted, not taken back by a counter-entry and
/// not one itself. Everything that acts on an entry asks this.
pub(super) async fn in_effect(db: &impl ConnectionTrait, entry: &journal_entry::Model) -> Result<bool, AppError> {
    if entry.status != JournalStatus::Posted.as_str() || entry.reverses_id.is_some() {
        return Ok(false);
    }
    // German books keep the reversed entry posted; its reversal names it.
    let reversals = journal_entry::Entity::find()
        .filter(journal_entry::Column::ReversesId.eq(entry.id.as_str()))
        .count(db)
        .await
        .map_err(database)?;
    Ok(reversals == 0
        && !vat_filing::was_taken_back(db, &entry.id).await?
        && !vat_filing::is_counter(db, &entry.id).await?)
}

/// Refuses to act on a record whose booking was reversed.
pub(super) async fn ensure_booked(db: &impl ConnectionTrait, entry_id: Option<&str>) -> Result<(), AppError> {
    let Some(id) = entry_id else { return Ok(()) };
    let found = JournalRepo::find_entry_by_id(db, id).await.map_err(database)?;
    match found {
        Some(entry) if !in_effect(db, &entry).await? => Err(AppError::Refused {
            code: "booking_reversed",
            message: "The booking of this record was reversed in the journal. Book there instead.".into(),
        }),
        _ => Ok(()),
    }
}

impl JournalService {
    /// Reverse an entry on request of a user. An entry behind a bank transaction is
    /// undone there, or the transaction would stay matched without a payment. The
    /// booking of a document is refused (see `document_booking`).
    pub async fn reverse_by_hand(
        db: &DatabaseConnection,
        id: &str,
        user_id: &str,
    ) -> Result<(journal_entry::Model, Vec<journal_line::Model>), AppError> {
        let _matching = super::settling_lock::lock_matching().await;
        let _settling = super::settling_lock::lock_settling().await;
        let txn = db.begin().await.map_err(|e| AppError::Database(e.to_string()))?;
        if super::bank_match_targets::entry_in_use(&txn, id).await? {
            return Err(AppError::Refused {
                code: "bank_entry_matched",
                message: "This entry belongs to a matched bank transaction. Undo the match in Banking instead: that \
                          reverses the entry and opens the invoice, expense or salary again."
                    .into(),
            });
        }
        super::books_state::refuse_if_recorded(&txn, id).await?;
        super::document_booking::release(&txn, id, user_id).await?;
        let done = Self::reverse_entry(&txn, id, user_id).await?;
        txn.commit().await.map_err(|e| AppError::Database(e.to_string()))?;
        Ok(done)
    }

    /// Does not take the settling lock: cancelling an invoice or expense calls
    /// this while holding it.
    pub async fn reverse_entry<C: ConnectionTrait + TransactionTrait>(
        db: &C,
        id: &str,
        user_id: &str,
    ) -> Result<Written, AppError> {
        let txn = db.begin().await.map_err(database)?;
        // Writing first makes a second reversal of this entry wait for this one.
        txn.execute(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            "UPDATE journal_entries SET updated_at = updated_at WHERE id = ?",
            [id.into()],
        ))
        .await
        .map_err(database)?;
        let written = reverse(&txn, id, user_id).await?;
        txn.commit().await.map_err(database)?;
        tracing::info!(journal_id = %id, action = "reversed", "Journal entry reversed");
        Ok(written)
    }
}

async fn reverse(db: &impl ConnectionTrait, id: &str, user_id: &str) -> Result<Written, AppError> {
    let entry = JournalRepo::find_entry_by_id(db, id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Journal entry not found".to_string()))?;

    if entry.status != JournalStatus::Posted.as_str() {
        return Err(AppError::Validation(format!("Cannot reverse entry with status '{}'", entry.status)));
    }
    if !in_effect(db, &entry).await? {
        return Err(already());
    }

    let original_lines = JournalRepo::find_lines_by_entry(db, id).await.map_err(database)?;
    // Swap debits and credits.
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

    // German books keep both entries in the reports, so nothing reported
    // changes. An entry of a handed-in return stays as declared too. Both, and
    // the reversal of a locked entry, go into today or a later open day.
    let german = books_service::german_company(db).await?.is_some();
    let filed = vat_filing::changes_filed(db, id, entry.date).await?;
    let open = books_service::open_date(db, entry.date).await?;
    let date = if filed.is_none() && open == entry.date {
        entry.date
    } else {
        open.max(chrono::Local::now().date_naive())
    };
    books_service::ensure_unlocked(db, date).await?;
    validate_fiscal_year(db, date).await?;

    let description = format!("Reversal of: {}", entry.description);
    let reference = format!("REV-{}", entry.reference.as_deref().unwrap_or(&entry.id));
    let (reversal, mut lines) = JournalService::write(
        db,
        date,
        &description,
        Some(reference),
        entry.currency_id.clone(),
        entry.exchange_rate,
        Some(user_id.to_string()),
        Some(entry.id.clone()),
        reversal_lines,
    )
    .await
    .map_err(|e| match e {
        AppError::Database(text) => database(DbErr::Custom(text)),
        other => other,
    })?;

    // Each reversal line takes back the same amount in the foreign currency,
    // also where the entry had no single rate.
    for (line, original) in lines.iter_mut().zip(&original_lines) {
        let mut model: journal_line::ActiveModel = line.clone().into();
        model.currency_amount = Set(original.currency_amount);
        model.base_currency_amount = Set(original.base_currency_amount);
        *line = JournalRepo::update_line(db, model).await.map_err(database)?;
    }

    if let Some(period) = filed {
        // The marker first: the database takes one counter-entry per entry.
        vat_filing::taken_back(db, &reversal.id, id, period).await?;
    }
    if german {
        let reversal = JournalService::post_entry_as(db, &reversal.id, Some(user_id)).await?;
        return Ok((reversal, lines));
    }
    let taken_back_only = filed.is_some();
    let mut model: journal_entry::ActiveModel = reversal.into();
    model.status = Set(match taken_back_only {
        true => JournalStatus::Posted,
        false => JournalStatus::Reversed,
    }
    .to_string());
    let reversal = JournalRepo::update_entry(db, model).await.map_err(database)?;
    if !taken_back_only {
        // The pair cancels out on the same date, so both carry `reversed` and
        // reports (which read `posted`) skip both. Left as a draft, posting the
        // reversal later would subtract the amount a second time.
        let mut original: journal_entry::ActiveModel = entry.into();
        original.status = Set(JournalStatus::Reversed.to_string());
        original.updated_at = Set(Utc::now().naive_utc());
        JournalRepo::update_entry(db, original).await.map_err(database)?;
    }
    Ok((reversal, lines))
}
