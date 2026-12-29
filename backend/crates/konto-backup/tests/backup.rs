//! Backup and restore against real encrypted databases.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use konto_backup::*;
use konto_crypto::{aead, Dek};
use konto_db::connection::{establish_sqlite, single_connection};
use konto_migration::Migrator;
use sea_orm::{ConnectionTrait, DatabaseConnection, Statement};
use sea_orm_migration::MigratorTrait;
use std::fs;
use std::path::{Path, PathBuf};

const PASSWORD: &str = "correct horse battery";
const RECEIPT: &[u8] = b"RECEIPT-CONTENT-MARKER";
const COMPANY: &str = "Muster & Söhne GmbH";

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("konto-backup-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// A data directory of one computer.
    fn device(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir_all(dir.join("uploads/expense-receipts/e1")).unwrap();
        dir
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute_unprepared(sql).await.unwrap();
}

async fn text(dir: &Path, dek: &Dek, sql: &str) -> String {
    let db = establish_sqlite(&dir.join(DB_FILE), Some(dek)).await.unwrap();
    let row = db.query_one(Statement::from_string(db.get_database_backend(), sql.to_string()));
    let value = row.await.unwrap().unwrap().try_get_by_index(0).unwrap();
    db.close().await.unwrap();
    value
}

const NAME: &str = "SELECT legal_name FROM company_settings";

/// Fill a data directory. `leave_out` drops that many of the newest migrations.
async fn books(dir: &Path, dek: &Dek, name: &str, leave_out: usize) -> DatabaseConnection {
    let db = establish_sqlite(&dir.join(DB_FILE), Some(dek)).await.unwrap();
    let steps = Migrator::migrations().len() - leave_out;
    Migrator::up(&single_connection(&db).await.unwrap(), Some(steps as u32)).await.unwrap();
    exec(&db, "DELETE FROM company_settings").await;
    add_settings(&db, name).await;
    let sealed = aead::seal(dek.as_bytes(), RECEIPT).unwrap();
    fs::write(dir.join("uploads/expense-receipts/e1/r1.pdf"), sealed).unwrap();
    db
}

async fn add_settings(db: &DatabaseConnection, name: &str) {
    // Fill whatever columns the schema requires.
    let cols = db
        .query_all(Statement::from_string(
            db.get_database_backend(),
            "SELECT name, type FROM pragma_table_info('company_settings') \
             WHERE \"notnull\" = 1 AND dflt_value IS NULL AND name <> 'legal_name'"
                .to_string(),
        ))
        .await
        .unwrap();
    let names: Vec<String> = cols.iter().map(|r| r.try_get_by_index(0).unwrap()).collect();
    let list: String = names.iter().map(|n| format!(", \"{n}\"")).collect();
    let values = ", '1'".repeat(names.len());
    exec(db, &format!("INSERT INTO company_settings (legal_name{list}) VALUES ('{name}'{values})")).await;
}

async fn backup(dir: &Path, dek: &Dek, public: Option<&Path>, dest: &Path) -> Result<Vec<String>> {
    let source = Source { data_dir: dir, dek, public_dir: public, app_version: "1.2.3" };
    create_backup(&source, dest, PASSWORD).await.map(|c| c.skipped)
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() { found.extend(files_in(&p)) } else { found.push(p) }
    }
    found
}

/// Nothing below `dir` may contain readable data.
fn assert_no_plaintext(dir: &Path) {
    for file in files_in(dir) {
        let bytes = fs::read(&file).unwrap();
        for marker in [RECEIPT, COMPANY.as_bytes(), b"SQLite format 3"] {
            let found = bytes.windows(marker.len()).any(|w| w == marker);
            assert!(!found, "plaintext in {}", file.display());
        }
    }
}

#[tokio::test]
async fn restores_on_another_computer_with_another_key() {
    let tmp = Tmp::new("roundtrip");
    let (a, b) = (tmp.device("a"), tmp.device("b"));
    let (key_a, key_b) = (Dek::generate().unwrap(), Dek::generate().unwrap());
    let (public_a, public_b) = (tmp.0.join("pub-a"), tmp.0.join("pub-b"));
    fs::create_dir_all(public_a.join("avatars")).unwrap();
    fs::create_dir_all(&public_b).unwrap();
    fs::write(public_a.join("logo.png"), aead::seal(key_a.as_bytes(), b"logo").unwrap()).unwrap();
    fs::write(public_b.join("logo.png"), b"other logo").unwrap();
    fs::create_dir_all(public_a.join("receipts")).unwrap();
    fs::write(public_a.join("receipts/scan.html"), b"page").unwrap();
    fs::write(public_a.join("unrelated.txt"), b"not ours").unwrap();

    // The app keeps its connections open during a backup.
    let open = books(&a, &key_a, COMPANY, 0).await;
    exec(&open, "INSERT INTO users (id, email, password_hash, full_name, language, role_id, is_active, created_at, \
                 updated_at) VALUES ('u', 'a@example.com', '-', 'A', 'en', 'role-admin', 1, '2027-01-01', '2027-01-01')").await;
    exec(&open, "INSERT INTO api_keys (id, user_id, name, start, key_hash, read_only, created_at) \
                 VALUES ('k', 'u', 'Shop', 'konto_ab', 'hash', 1, '2027-01-01')").await;
    let out = tmp.0.join("out");
    fs::create_dir_all(&out).unwrap();
    let file = out.join("x.kontobackup");
    let skipped = backup(&a, &key_a, Some(&public_a), &file).await.unwrap();
    assert_eq!(skipped, ["receipts/scan.html"], "left out, and said so");
    exec(&open, "UPDATE company_settings SET legal_name = 'Later'").await;
    open.close().await.unwrap();

    assert_eq!(files_in(&out).len(), 1, "no partial file left");
    assert!(!a.join("backup-tmp").exists());
    assert_no_plaintext(&out);
    assert!(!backup_state(&a, chrono::Utc::now()).overdue);
    assert!(backup_state(&a, chrono::Utc::now() + chrono::Duration::days(31)).overdue);

    let info = inspect_backup(&file, PASSWORD).unwrap();
    assert_eq!(info.company.as_deref(), Some(COMPANY));
    assert_eq!(info.app_version, "1.2.3");

    // The new computer already ran the app once and has an empty database.
    books(&b, &key_b, "Empty", 0).await.close().await.unwrap();
    let staged = stage_restore(&b, &file, PASSWORD, &key_b).await.unwrap();
    assert_no_plaintext(&b);
    staged.activate(None).unwrap();
    let again = stage_restore(&b, &file, PASSWORD, &key_b).await;
    assert_eq!(again.err().unwrap().code(), "pending");
    assert_eq!(text(&b, &key_b, NAME).await, "Empty", "unchanged until the restart");

    swap::on_start(&b).unwrap();
    swap::starting(&b).unwrap();
    assert_eq!(text(&b, &key_b, NAME).await, COMPANY);
    // The user comes along, the API key does not.
    let left = "SELECT (SELECT count(*) FROM users WHERE id = 'u') || ' ' || (SELECT count(*) FROM api_keys)";
    assert_eq!(text(&b, &key_b, left).await, "1 0");
    swap::started(&b, &key_b, Some(&public_b)).unwrap();
    let blob = fs::read(b.join("uploads/expense-receipts/e1/r1.pdf")).unwrap();
    assert_eq!(aead::open(key_b.as_bytes(), &blob).unwrap(), RECEIPT);
    let logo = fs::read(public_b.join("logo.png")).unwrap();
    assert_eq!(aead::open(key_b.as_bytes(), &logo).unwrap(), b"logo");
    assert!(!public_b.join("unrelated.txt").exists());
    assert_no_plaintext(&b);

    // The replaced database is still there and opens with its key.
    let previous = fs::read_dir(&b).unwrap().map(|e| e.unwrap().path()).find(|p| {
        p.file_name().unwrap().to_str().unwrap().starts_with("before-restore-")
    });
    assert_eq!(text(&previous.unwrap(), &key_b, NAME).await, "Empty");
}

/// Every refused backup must leave the data directory exactly as it was.
async fn assert_refused(dir: &Path, dek: &Dek, file: &Path, password: &str, code: &str) {
    let before: Vec<_> = files_in(dir).into_iter().map(|p| (fs::read(&p).unwrap(), p)).collect();
    let err = stage_restore(dir, file, password, dek).await.err().expect("must be refused");
    assert_eq!(err.code(), code, "{err}");
    swap::on_start(dir).unwrap();
    let after: Vec<_> = files_in(dir).into_iter().map(|p| (fs::read(&p).unwrap(), p)).collect();
    assert!(before == after, "data directory changed");
}

#[tokio::test]
async fn refuses_wrong_password_and_any_damage() {
    let tmp = Tmp::new("damage");
    let (a, b) = (tmp.device("a"), tmp.device("b"));
    let (key_a, key_b) = (Dek::generate().unwrap(), Dek::generate().unwrap());
    books(&a, &key_a, COMPANY, 0).await.close().await.unwrap();
    books(&b, &key_b, "Current", 0).await.close().await.unwrap();
    let file = tmp.0.join("x.kontobackup");
    backup(&a, &key_a, None, &file).await.unwrap();

    assert_refused(&b, &key_b, &file, "wrong password", "wrong_password").await;
    let good = fs::read(&file).unwrap();
    let bad = tmp.0.join("bad");
    for at in [good.len() / 3, good.len() / 2, good.len() - 1] {
        let mut bytes = good.clone();
        bytes[at] ^= 1;
        fs::write(&bad, bytes).unwrap();
        assert_refused(&b, &key_b, &bad, PASSWORD, "damaged").await;
    }
    for len in [good.len() - 1, good.len() / 2, 1000] {
        fs::write(&bad, &good[..len]).unwrap();
        assert_refused(&b, &key_b, &bad, PASSWORD, "damaged").await;
    }
    fs::write(&bad, b"something else entirely").unwrap();
    assert_refused(&b, &key_b, &bad, PASSWORD, "not_a_backup").await;
    let mut newer = good.clone();
    newer[8] = 2;
    fs::write(&bad, newer).unwrap();
    assert_refused(&b, &key_b, &bad, PASSWORD, "too_new").await;

    // Hostile key derivation settings are refused before any memory is used.
    let header_len = u32::from_le_bytes(good[10..14].try_into().unwrap()) as usize;
    let header = String::from_utf8(good[14..14 + header_len].to_vec()).unwrap();
    let hostile = header.replace("65536", "4294967295");
    assert_ne!(header, hostile);
    let mut bytes = good[..10].to_vec();
    bytes.extend_from_slice(&(hostile.len() as u32).to_le_bytes());
    bytes.extend_from_slice(hostile.as_bytes());
    bytes.extend_from_slice(&good[14 + header_len..]);
    fs::write(&bad, bytes).unwrap();
    assert_refused(&b, &key_b, &bad, PASSWORD, "damaged").await;
}

#[tokio::test]
async fn an_unfinished_restore_changes_nothing() {
    let tmp = Tmp::new("interrupted");
    let a = tmp.device("a");
    let key = Dek::generate().unwrap();
    let db = books(&a, &key, COMPANY, 0).await;
    let file = tmp.0.join("x.kontobackup");
    backup(&a, &key, None, &file).await.unwrap();
    exec(&db, "UPDATE company_settings SET legal_name = 'Newer'").await;
    db.close().await.unwrap();

    // Dropped before it was confirmed.
    drop(stage_restore(&a, &file, PASSWORD, &key).await.unwrap());
    assert!(!a.join("restore-staging").exists());
    // Killed while staging: no destructor runs.
    std::mem::forget(stage_restore(&a, &file, PASSWORD, &key).await.unwrap());
    swap::on_start(&a).unwrap();
    assert!(!a.join("restore-staging").exists());
    assert_eq!(text(&a, &key, NAME).await, "Newer");

    // Restored data that does not start.
    stage_restore(&a, &file, PASSWORD, &key).await.unwrap().activate(None).unwrap();
    swap::on_start(&a).unwrap();
    assert_eq!(text(&a, &key, NAME).await, COMPANY);
    assert!(swap::undo(&a).unwrap());
    assert_eq!(text(&a, &key, NAME).await, "Newer");
}

#[tokio::test]
async fn migrates_older_backups_and_refuses_newer_ones() {
    let tmp = Tmp::new("schema");
    let (old, new, b) = (tmp.device("old"), tmp.device("new"), tmp.device("b"));
    let (key, key_b) = (Dek::generate().unwrap(), Dek::generate().unwrap());
    books(&b, &key_b, "Current", 0).await.close().await.unwrap();

    let db = books(&new, &key, COMPANY, 0).await;
    exec(&db, "INSERT INTO seaql_migrations VALUES ('m20990101_000001_future', 0)").await;
    db.close().await.unwrap();
    let file = tmp.0.join("new.kontobackup");
    backup(&new, &key, None, &file).await.unwrap();
    assert_refused(&b, &key_b, &file, PASSWORD, "too_new").await;

    books(&old, &key, COMPANY, 5).await.close().await.unwrap();
    let file = tmp.0.join("old.kontobackup");
    backup(&old, &key, None, &file).await.unwrap();
    stage_restore(&b, &file, PASSWORD, &key_b).await.unwrap().activate(None).unwrap();
    swap::on_start(&b).unwrap();
    let count = "SELECT CAST(count(*) AS TEXT) FROM seaql_migrations";
    assert_eq!(text(&b, &key_b, count).await, Migrator::migrations().len().to_string());
    assert_eq!(text(&b, &key_b, NAME).await, COMPANY);
}

#[tokio::test]
async fn refuses_unsafe_requests() {
    let tmp = Tmp::new("requests");
    let a = tmp.device("a");
    let key = Dek::generate().unwrap();
    books(&a, &key, COMPANY, 0).await.close().await.unwrap();
    let source = Source { data_dir: &a, dek: &key, public_dir: None, app_version: "1" };
    let short = create_backup(&source, &tmp.0.join("x"), "short").await;
    assert_eq!(short.err().unwrap().code(), "password_too_short");
    let inside = create_backup(&source, &a.join("uploads/x"), PASSWORD).await;
    assert_eq!(inside.err().unwrap().code(), "bad_location");
    // A failed backup keeps the older file and leaves nothing behind.
    let dest = tmp.0.join("kept");
    fs::write(&dest, "older backup").unwrap();
    let wrong = Dek::generate().unwrap();
    assert!(backup(&a, &wrong, None, &dest).await.is_err());
    assert_eq!(fs::read(&dest).unwrap(), b"older backup");
    assert!(!a.join("backup-tmp").exists());
}
