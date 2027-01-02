//! Entries that an earlier version let somebody reverse twice.

use konto_common::error::AppError;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement};
use serde::Serialize;

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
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
