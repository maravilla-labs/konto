use konto_crypto::Dek;
use konto_migration::Migrator;
use sea_orm::SqlxSqliteConnector;
use sea_orm_migration::MigratorTrait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqlitePoolOptions};
use sqlx::{ConnectOptions, Connection};
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use crate::error::{BackupError, Result};

fn options(path: &Path, key: &Dek) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .busy_timeout(Duration::from_secs(30))
        .pragma("key", format!("\"x'{}'\"", key.to_hex()))
        // Slow statements are logged with their text, which for rekey is a key.
        .disable_statement_logging()
}

async fn check(conn: &mut SqliteConnection) -> Result<()> {
    let damaged = |e: &dyn std::fmt::Display| BackupError::Damaged(format!("database: {e}"));
    let rows: Vec<String> = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_all(conn)
        .await
        .map_err(|e| damaged(&e))?;
    if rows.len() == 1 && rows[0] == "ok" {
        Ok(())
    } else {
        Err(damaged(&rows.join("; ")))
    }
}

async fn rekey(conn: &mut SqliteConnection, key: &Dek) -> Result<()> {
    let sql = zeroize::Zeroizing::new(format!("PRAGMA rekey = \"x'{}'\"", key.to_hex()));
    sqlx::query(&sql).execute(conn).await.map_err(BackupError::db)?;
    Ok(())
}

/// Write a consistent copy of the live database to `out`, encrypted with
/// `out_key`. The app may keep reading and writing. Returns the company name.
pub(crate) async fn snapshot(db: &Path, key: &Dek, out: &Path, out_key: &Dek) -> Result<Option<String>> {
    let target = out.to_str().ok_or_else(|| BackupError::db("path is not valid Unicode"))?;
    let mut conn = options(db, key).connect().await.map_err(BackupError::db)?;
    // The copy inherits the key of the source, so it is never plaintext.
    let copied = sqlx::query("VACUUM INTO ?").bind(target).execute(&mut conn).await;
    let _ = conn.close().await;
    copied.map_err(BackupError::db)?;

    let mut conn = options(out, key).connect().await.map_err(BackupError::db)?;
    let result = async {
        rekey(&mut conn, out_key).await?;
        check(&mut conn).await?;
        let name: Option<String> =
            sqlx::query_scalar("SELECT legal_name FROM company_settings LIMIT 1")
                .fetch_optional(&mut conn)
                .await
                .map_err(BackupError::db)?;
        Ok(name.filter(|n| !n.is_empty()))
    }
    .await;
    conn.close().await.map_err(BackupError::db)?;
    result
}

/// Check a database taken from a backup, move it to the device key and bring it
/// to the current schema.
pub(crate) async fn adopt(path: &Path, from: &Dek, to: &Dek) -> Result<()> {
    let mut conn = options(path, from).connect().await.map_err(|e| {
        BackupError::Damaged(format!("the database does not open: {e}"))
    })?;
    let result = async {
        check(&mut conn).await?;
        refuse_newer(&mut conn).await?;
        rekey(&mut conn, to).await
    }
    .await;
    conn.close().await.map_err(BackupError::db)?;
    result?;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options(path, to))
        .await
        .map_err(BackupError::db)?;
    let db = SqlxSqliteConnector::from_sqlx_sqlite_pool(pool);
    let migrated = Migrator::up(&db, None).await;
    db.close().await.map_err(BackupError::db)?;
    migrated.map_err(BackupError::db)?;

    let mut conn = options(path, to).connect().await.map_err(BackupError::db)?;
    let result = async {
        // API keys stay behind: a revoked one would work again, and books from
        // elsewhere would bring keys nobody here knows about.
        sqlx::query("DELETE FROM api_keys").execute(&mut conn).await.map_err(BackupError::db)?;
        check(&mut conn).await
    }
    .await;
    conn.close().await.map_err(BackupError::db)?;
    result?;
    // Only the main file is moved into place, so it must be complete by itself.
    if ["-wal", "-journal"].iter().any(|s| with_suffix(path, s).exists()) {
        return Err(BackupError::db("the restored database was not closed cleanly"));
    }
    Ok(())
}

/// A migration this version does not know means a newer version wrote the data.
async fn refuse_newer(conn: &mut SqliteConnection) -> Result<()> {
    let applied: Vec<String> = sqlx::query_scalar("SELECT version FROM seaql_migrations")
        .fetch_all(conn)
        .await
        .map_err(|_| BackupError::Damaged("this is not a Konto database".into()))?;
    let known: HashSet<String> =
        Migrator::migrations().iter().map(|m| m.name().to_string()).collect();
    if applied.is_empty() {
        return Err(BackupError::Damaged("this is not a Konto database".into()));
    }
    if applied.iter().any(|v| !known.contains(v)) {
        return Err(BackupError::TooNew);
    }
    Ok(())
}

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}
