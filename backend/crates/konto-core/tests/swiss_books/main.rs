//! A made-up Swiss company keeps its books for a year. Every booking and report
//! is compared with stored results, so that no change to the code and no upgrade
//! of an existing database can alter Swiss figures unnoticed.
//!
//! `KONTO_WRITE_SNAPSHOT=1` writes the stored results again. `books.sql` was
//! written by the version before accounts had roles and stays as it is.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod scenario;
mod snapshot;

use konto_db::entities::fiscal_year;
use konto_migration::Migrator;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;
use std::path::PathBuf;

/// The last migration of the version that wrote `books.sql`.
const BOOKS_VERSION: &str = "m20240101_000105_api_keys";

async fn empty_database() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    Database::connect(opts).await.unwrap()
}

fn stored(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/swiss_books").join(name)
}

fn compare(name: &str, text: &str) {
    let path = stored(name);
    if std::env::var_os("KONTO_WRITE_SNAPSHOT").is_some() {
        std::fs::write(&path, text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    for (i, (want, got)) in expected.lines().zip(text.lines()).enumerate() {
        assert_eq!(want, got, "{name}, line {}", i + 1);
    }
    assert_eq!(expected.lines().count(), text.lines().count(), "{name}: number of lines");
}

#[tokio::test]
async fn bookings_and_reports_stay_the_same() {
    let db = empty_database().await;
    Migrator::up(&db, None).await.unwrap();
    scenario::keep_books(&db).await;
    compare("journal.txt", &snapshot::journal(&db).await);
    compare("reports.txt", &snapshot::reports(&db).await);
    scenario::close_year(&db).await;
    compare("closed.txt", &snapshot::closed(&db).await);
    if std::env::var_os("KONTO_WRITE_BOOKS").is_some() {
        std::fs::write(stored("books.sql"), snapshot::dump(&db).await).unwrap();
    }
}

#[tokio::test]
async fn upgraded_books_keep_their_figures() {
    let db = empty_database().await;
    let before = Migrator::migrations().iter().position(|m| m.name() == BOOKS_VERSION).unwrap() + 1;
    Migrator::up(&db, Some(before as u32)).await.unwrap();
    db.execute_unprepared("PRAGMA foreign_keys = OFF").await.unwrap();
    db.execute_unprepared(&std::fs::read_to_string(stored("books.sql")).unwrap()).await.unwrap();
    db.execute_unprepared("PRAGMA foreign_keys = ON").await.unwrap();

    Migrator::up(&db, None).await.unwrap();
    assert_eq!(fiscal_year::Entity::find().count(&db).await.unwrap(), 2);
    compare("closed.txt", &snapshot::closed(&db).await);
    // The next year is booked the same way as in a new database.
    scenario::first_bookings_of_next_year(&db).await;
    compare("next_year.txt", &snapshot::next_year(&db).await);

    let fresh = empty_database().await;
    Migrator::up(&fresh, None).await.unwrap();
    scenario::keep_books(&fresh).await;
    scenario::close_year(&fresh).await;
    scenario::first_bookings_of_next_year(&fresh).await;
    compare("next_year.txt", &snapshot::next_year(&fresh).await);
}
