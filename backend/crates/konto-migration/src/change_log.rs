use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, Statement};

/// Master data whose old values a German company has to be able to show.
const WATCHED: [&str; 5] = ["company_settings", "contacts", "accounts", "vat_rates", "bank_accounts"];

/// Writes every changed or removed value of the watched tables to the change
/// log, whatever changed it. Run after the migrations on every start, so that
/// columns added later are watched too.
pub async fn watch_master_data<C: ConnectionTrait>(db: &C) -> Result<(), DbErr> {
    for table in WATCHED {
        let backend = db.get_database_backend();
        let columns = db
            .query_all(Statement::from_string(backend, format!("SELECT name FROM pragma_table_info('{table}')")))
            .await?
            .iter()
            .map(|row| row.try_get::<String>("", "name"))
            .collect::<Result<Vec<_>, _>>()?;
        let columns: Vec<&String> = columns
            .iter()
            .filter(|c| *c != "id" && *c != "updated_at")
            .collect();
        let entry = |action: &str, old: String, new: String, when: String| {
            format!(
                "SELECT lower(hex(randomblob(16))), NULL, '{action}', '{table}', OLD.id, {old}, {new}, \
                 strftime('%Y-%m-%d %H:%M:%S', 'now') WHERE {when}"
            )
        };
        let changed = columns
            .iter()
            .map(|c| {
                entry("changed", format!("json_object('{c}', OLD.{c})"), format!("json_object('{c}', NEW.{c})"),
                    format!("OLD.{c} IS NOT NEW.{c}"))
            })
            .collect::<Vec<_>>()
            .join(" UNION ALL ");
        let removed = columns
            .iter()
            .map(|c| entry("removed", format!("json_object('{c}', OLD.{c})"), "NULL".into(), format!("OLD.{c} IS NOT NULL")))
            .collect::<Vec<_>>()
            .join(" UNION ALL ");
        for (event, select) in [("UPDATE", changed), ("DELETE", removed)] {
            let name = format!("log_{table}_{}", event.to_lowercase());
            db.execute_unprepared(&format!("DROP TRIGGER IF EXISTS {name}")).await?;
            db.execute_unprepared(&format!(
                "CREATE TRIGGER {name} AFTER {event} ON {table} \
                 WHEN (SELECT chart FROM company_settings LIMIT 1) LIKE 'de-%' BEGIN \
                 INSERT INTO audit_log (id, user_id, action, entity_type, entity_id, old_values, new_values, created_at) \
                 {select}; END"
            ))
            .await?;
        }
    }
    Ok(())
}
