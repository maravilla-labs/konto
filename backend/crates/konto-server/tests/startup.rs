//! Starting on a database file, with the connection pool the app really uses.
//! The other tests run on one in-memory connection and miss pool problems.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use konto_common::config::AppConfig;
use konto_core::services::storage::local::LocalStorage;
use konto_crypto::Dek;
use konto_db::connection::establish_sqlite;
use konto_migration::Migrator;
use konto_server::startup::build_state;
use sea_orm::{ConnectionTrait, DatabaseConnection, Statement};
use sea_orm_migration::MigratorTrait;

async fn start(db: DatabaseConnection) {
    let config = AppConfig {
        database_url: String::new(),
        jwt_secret: "test".into(),
        jwt_access_expires_secs: 900,
        jwt_refresh_expires_secs: 3600,
        server_host: String::new(),
        server_port: 0,
        cors_origin: "http://localhost".into(),
    };
    build_state(&config, Arc::new(LocalStorage::new("storage")), db).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn migrates_a_database_file_and_starts_again() {
    let dir = std::env::temp_dir().join(format!("konto-startup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, key) in [("plain.db", None), ("encrypted.db", Some(Dek::from_bytes([7; 32])))] {
        let path = dir.join(name);
        for _ in 0..2 {
            let db = establish_sqlite(&path, key.as_ref()).await.unwrap();
            start(db.clone()).await;
            let sql = "SELECT COUNT(*) AS n FROM seaql_migrations";
            let row = db.query_one(Statement::from_string(db.get_database_backend(), sql)).await;
            let done: i32 = row.unwrap().unwrap().try_get("", "n").unwrap();
            assert_eq!(usize::try_from(done).unwrap(), Migrator::migrations().len());
            db.close().await.unwrap();
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
