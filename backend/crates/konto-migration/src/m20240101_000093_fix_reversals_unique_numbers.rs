use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Numbers that must never be handed out twice.
const NUMBERS: [(&str, &str); 4] = [
    ("invoices", "invoice_number"),
    ("credit_notes", "credit_note_number"),
    ("expenses", "expense_number"),
    ("documents", "doc_number"),
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        // Reversals used to be created as drafts. Reports already skip the
        // reversed original, so a reversal that is posted later counts twice.
        // Mark it `reversed` like its original. Posted ones inside a closed
        // fiscal year stay: those figures were reported and need a person.
        let fixed = db
            .execute_unprepared(
                "UPDATE journal_entries SET status = 'reversed' \
                 WHERE status IN ('draft', 'posted') AND reference LIKE 'REV-%' \
                 AND EXISTS (SELECT 1 FROM journal_entries o WHERE o.status = 'reversed' \
                     AND o.id <> journal_entries.id AND o.date = journal_entries.date \
                     AND journal_entries.reference = 'REV-' || COALESCE(o.reference, o.id) \
                     AND journal_entries.description = 'Reversal of: ' || o.description) \
                 AND NOT (status = 'posted' AND EXISTS (SELECT 1 FROM fiscal_years f \
                     WHERE f.status = 'closed' \
                     AND journal_entries.date BETWEEN f.start_date AND f.end_date))",
            )
            .await?;
        if fixed.rows_affected() > 0 {
            tracing::info!("Marked {} old reversal entries as reversed", fixed.rows_affected());
        }

        for (table, column) in NUMBERS {
            let sql = format!(
                "CREATE UNIQUE INDEX IF NOT EXISTS uq_{table}_{column} ON {table} ({column})"
            );
            // Existing duplicates must not stop the app from starting (TD-066).
            if let Err(e) = db.execute_unprepared(&sql).await {
                tracing::warn!("{table}.{column} has duplicates, no unique index added: {e}");
            }
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for (table, column) in NUMBERS {
            db.execute_unprepared(&format!("DROP INDEX IF EXISTS uq_{table}_{column}")).await?;
        }
        Ok(())
    }
}
