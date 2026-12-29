//! Starting on an encrypted file with the connection pool of the real app.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use konto_common::config::AppConfig;
use konto_core::services::storage::local::LocalStorage;
use konto_crypto::Dek;
use konto_db::connection::{establish_sqlite, single_connection};
use konto_migration::Migrator;
use konto_server::startup::build_state;
use sea_orm::{ConnectionTrait, Statement};
use sea_orm_migration::MigratorTrait;

#[tokio::test(flavor = "multi_thread")]
async fn updates_an_encrypted_file_through_the_real_pool() {
    let config = AppConfig {
        database_url: String::new(),
        jwt_secret: "test".into(),
        jwt_access_expires_secs: 900,
        jwt_refresh_expires_secs: 3600,
        server_host: String::new(),
        server_port: 0,
        cors_origin: "http://localhost".into(),
    };
    let dir = std::env::temp_dir().join(format!("konto-startup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dek = Dek::generate().unwrap();

    // An existing database of version beta.8, then the first start of this one.
    let beta_8 = Migrator::migrations().iter().position(|m| m.name().contains("_000093_")).unwrap();
    let db = establish_sqlite(&dir.join("books.db"), Some(&dek)).await.unwrap();
    Migrator::up(&single_connection(&db).await.unwrap(), Some(beta_8 as u32)).await.unwrap();
    let storage = Arc::new(LocalStorage::new(dir.join("uploads").to_str().unwrap()));
    let state = build_state(&config, storage, db).await.unwrap();

    let sql = "SELECT group_concat(type) FROM pragma_table_info('expenses') \
               WHERE name IN ('advances', 'total_reimbursement')";
    let row = Statement::from_string(state.db.get_database_backend(), sql.to_string());
    let types: String = state.db.query_one(row).await.unwrap().unwrap().try_get_by_index(0).unwrap();
    assert_eq!(types, "REAL,REAL");
    state.db.close().await.unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
