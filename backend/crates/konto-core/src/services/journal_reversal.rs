//! Reversing a posted entry. An entry is reversed once: looking, writing and
//! posting happen in one transaction, and the database refuses a second
//! reversal (see the migration that adds `journal_one_reversal`).

use chrono::Utc;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{journal_entry, journal_line};
use konto_db::repository::journal_repo::JournalRepo;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, EntityTrait,
    PaginatorTrait, QueryFilter, Set, Statement, TransactionTrait,
};
use serde::Serialize;

use super::books_service;
use super::journal_service::{JournalLineInput, JournalService};

type Written = (journal_entry::Model, Vec<journal_line::Model>);

fn database(e: DbErr) -> AppError {
    let text = e.to_string();
    if text.contains("journal_one_reversal") || text.contains("journal_entries.reverses_id") {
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

impl JournalService {
    /// Does not take the settling lock: cancelling an invoice or expense calls
    /// this while holding it.
    pub async fn reverse_entry(db: &DatabaseConnection, id: &str, user_id: &str) -> Result<Written, AppError> {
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

async fn reverse(db: &DatabaseTransaction, id: &str, user_id: &str) -> Result<Written, AppError> {
    let entry = JournalRepo::find_entry_by_id(db, id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Journal entry not found".to_string()))?;

    if entry.status != JournalStatus::Posted.as_str() {
        return Err(AppError::Validation(format!("Cannot reverse entry with status '{}'", entry.status)));
    }
    ensure_reversible(db, &entry).await?;

    // German books keep both entries in the reports, so nothing reported
    // changes; the reversal of a locked entry goes into an open day.
    let german = books_service::german_company(db).await?.is_some();
    let date = books_service::open_date(db, entry.date).await?;
    let date = if date == entry.date { date } else { date.max(chrono::Local::now().date_naive()) };
    books_service::ensure_unlocked(db, date).await?;

    // Swap debits and credits.
    let reversal_lines: Vec<JournalLineInput> = JournalRepo::find_lines_by_entry(db, id)
        .await
        .map_err(database)?
        .into_iter()
        .map(|l| JournalLineInput {
            account_id: l.account_id,
            debit_amount: l.credit_amount,
            credit_amount: l.debit_amount,
            description: l.description,
            vat_rate_id: l.vat_rate_id,
        })
        .collect();

    let description = format!("Reversal of: {}", entry.description);
    let reference = format!("REV-{}", entry.reference.as_deref().unwrap_or(&entry.id));
    let (reversal, lines) = JournalService::write(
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

    if german {
        let reversal = JournalService::post_entry_as(db, &reversal.id, Some(user_id)).await?;
        return Ok((reversal, lines));
    }

    // The pair cancels out on the same date, so both carry `reversed` and
    // reports (which read `posted`) skip both. Left as a draft, posting the
    // reversal later would subtract the amount a second time.
    let mut original: journal_entry::ActiveModel = entry.into();
    original.status = Set(JournalStatus::Reversed.to_string());
    original.updated_at = Set(Utc::now().naive_utc());
    JournalRepo::update_entry(db, original).await.map_err(database)?;

    let mut model: journal_entry::ActiveModel = reversal.into();
    model.status = Set(JournalStatus::Reversed.to_string());
    let reversal = JournalRepo::update_entry(db, model).await.map_err(database)?;
    Ok((reversal, lines))
}

/// An entry is reversed once, and a reversal not at all.
async fn ensure_reversible(db: &DatabaseTransaction, entry: &journal_entry::Model) -> Result<(), AppError> {
    let reversals = journal_entry::Entity::find()
        .filter(journal_entry::Column::ReversesId.eq(entry.id.as_str()))
        .count(db)
        .await
        .map_err(database)?;
    if reversals > 0 || entry.reverses_id.is_some() {
        return Err(already());
    }
    Ok(())
}

/// An entry with more than one reversal, left by an earlier version.
#[derive(Debug, Serialize)]
pub struct ReversedTwice {
    pub id: String,
    pub date: String,
    pub reference: Option<String>,
    pub description: String,
    pub reversals: i64,
}

/// Versions that did not note which entry a reversal belongs to left only its
/// reference and text; there the entries alike are counted together.
const TWICE: &str = "\
    SELECT o.id AS id, CAST(o.date AS TEXT) AS date, o.reference AS reference, o.description AS description, \
      (SELECT COUNT(*) FROM journal_entries r WHERE r.reverses_id = o.id) AS reversals \
    FROM journal_entries o \
    WHERE (SELECT COUNT(*) FROM journal_entries r WHERE r.reverses_id = o.id) > 1 \
    UNION ALL \
    SELECT MIN(o.id), CAST(MIN(o.date) AS TEXT), o.reference, o.description, \
      (SELECT COUNT(*) FROM journal_entries r WHERE r.reverses_id IS NULL AND r.status = 'reversed' \
         AND r.reference = 'REV-' || COALESCE(o.reference, o.id) AND r.description = 'Reversal of: ' || o.description) \
    FROM journal_entries o \
    WHERE o.status = 'reversed' AND o.reverses_id IS NULL AND o.description NOT LIKE 'Reversal of: %' \
    GROUP BY COALESCE(o.reference, o.id), o.reference, o.description \
    HAVING (SELECT COUNT(*) FROM journal_entries r WHERE r.reverses_id IS NULL AND r.status = 'reversed' \
         AND r.reference = 'REV-' || COALESCE(o.reference, o.id) AND r.description = 'Reversal of: ' || o.description) > COUNT(*) \
    ORDER BY 2";

pub async fn reversed_twice(db: &DatabaseConnection) -> Result<Vec<ReversedTwice>, AppError> {
    let rows = db
        .query_all(Statement::from_string(DbBackend::Sqlite, TWICE.to_string()))
        .await
        .map_err(database)?;
    rows.into_iter()
        .map(|row| {
            Ok(ReversedTwice {
                id: row.try_get("", "id").map_err(database)?,
                date: row.try_get("", "date").map_err(database)?,
                reference: row.try_get("", "reference").map_err(database)?,
                description: row.try_get("", "description").map_err(database)?,
                reversals: row.try_get("", "reversals").map_err(database)?,
            })
        })
        .collect()
}
