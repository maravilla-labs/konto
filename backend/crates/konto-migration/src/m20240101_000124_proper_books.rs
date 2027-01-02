use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The books of a German company may not change unnoticed (§ 146 (4) AO).
const GERMAN: &str = "(SELECT chart FROM company_settings LIMIT 1) LIKE 'de-%'";

/// Numbers an entry in the order of posting and notes when and by whom.
const NUMBER: &str = "UPDATE journal_entries SET \
    posting_number = (SELECT COALESCE(MAX(posting_number), 0) + 1 FROM journal_entries), \
    posted_at = datetime('now'), posted_by = COALESCE(NEW.posted_by, NEW.created_by) \
    WHERE id = NEW.id";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for (table, column, kind) in [
            ("journal_entries", "posting_number", "INTEGER"),
            ("journal_entries", "posted_at", "TEXT"),
            ("journal_entries", "posted_by", "VARCHAR"),
            ("journal_entries", "reverses_id", "VARCHAR"),
            ("company_settings", "books_locked_until", "DATE"),
        ] {
            if !manager.has_column(table, column).await? {
                db.execute_unprepared(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}")).await?;
            }
        }
        db.execute_unprepared(
            "UPDATE journal_entries SET posted_at = updated_at, posted_by = created_by, \
             posting_number = (SELECT COUNT(*) FROM journal_entries o WHERE o.status <> 'draft' \
               AND (o.created_at, o.id) <= (journal_entries.created_at, journal_entries.id)) \
             WHERE status <> 'draft' AND posting_number IS NULL",
        )
        .await?;
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS issued_documents (\
             id VARCHAR PRIMARY KEY NOT NULL, document_type VARCHAR NOT NULL, document_id VARCHAR NOT NULL, \
             pdf BLOB NOT NULL, sha256 VARCHAR NOT NULL, created_at TEXT NOT NULL, \
             UNIQUE (document_type, document_id))",
        )
        .await?;

        for (name, event) in [("insert", "INSERT"), ("update", "UPDATE OF status")] {
            db.execute_unprepared(&format!(
                "CREATE TRIGGER IF NOT EXISTS journal_number_{name} AFTER {event} ON journal_entries \
                 WHEN NEW.status = 'posted' AND NEW.posting_number IS NULL BEGIN {NUMBER}; END"
            ))
            .await?;
        }

        let fixed = ["date", "description", "reference", "currency_id", "exchange_rate", "status",
            "posting_number", "posted_at", "posted_by", "reverses_id"]
            .map(|c| format!("NEW.{c} IS NOT OLD.{c}"))
            .join(" OR ");
        let posted = |row: &str| {
            format!("(SELECT posting_number FROM journal_entries WHERE id = {row}.journal_entry_id) IS NOT NULL")
        };
        let guards = [
            ("entry_change", "UPDATE ON journal_entries", format!("OLD.posting_number IS NOT NULL AND ({fixed})")),
            ("entry_delete", "DELETE ON journal_entries", "OLD.posting_number IS NOT NULL".to_string()),
            ("line_insert", "INSERT ON journal_lines", posted("NEW")),
            ("line_change", "UPDATE ON journal_lines", posted("OLD")),
            ("line_delete", "DELETE ON journal_lines", posted("OLD")),
            ("log_change", "UPDATE ON audit_log", "1".to_string()),
            ("log_delete", "DELETE ON audit_log", "1".to_string()),
            ("document_change", "UPDATE ON issued_documents", "1".to_string()),
            ("document_delete", "DELETE ON issued_documents", "1".to_string()),
            (
                "lock_back",
                "UPDATE OF books_locked_until ON company_settings",
                "OLD.books_locked_until IS NOT NULL AND (NEW.books_locked_until IS NULL \
                 OR NEW.books_locked_until < OLD.books_locked_until)"
                    .to_string(),
            ),
        ];
        for (name, event, when) in guards {
            db.execute_unprepared(&format!(
                "CREATE TRIGGER IF NOT EXISTS keep_{name} BEFORE {event} WHEN {GERMAN} AND ({when}) \
                 BEGIN SELECT RAISE(ABORT, 'These books cannot be changed afterwards'); END"
            ))
            .await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
