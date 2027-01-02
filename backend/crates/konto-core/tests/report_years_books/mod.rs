//! Eight invented calendar years, the same in every way of keeping them.
//!
//! By hand, per year: sales 10000, rent 4000, energy 500 (result 5500), a loan
//! of 1000 from an owner. Capital of 20000 is paid in at the start of 2019.
//! At the end of year n (1 to 8):
//!   bank 20000 + 6500 n, owner loan 1000 n, capital 20000,
//!   result of the year 5500, carried forward 5500 (n - 1).
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use chrono::NaiveDate;
use konto_core::import::import_service::ImportService;
use konto_core::services::account_service::AccountService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_db::entities::*;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

pub const YEARS: std::ops::RangeInclusive<i32> = 2019..=2026;

pub fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

pub fn n(v: i64) -> Decimal {
    Decimal::from(v)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Books {
    /// bexio journal as earlier versions imported it: openings and result moves booked.
    ImportedBefore,
    /// The same journal imported today, which skips them.
    ImportedToday,
    /// Kept in Konto, never closed, no openings.
    Native,
    /// Kept in Konto with every year but the last closed.
    NativeClosed,
    /// Kept in Konto the classic way: openings by hand and closed.
    NativeWithOpenings,
}

pub const ALL: [Books; 5] =
    [Books::ImportedBefore, Books::ImportedToday, Books::Native, Books::NativeClosed, Books::NativeWithOpenings];

/// date, debit, credit, amount
type Row = (NaiveDate, i32, i32, i64);

fn running(year: i32) -> Vec<Row> {
    let mut rows = vec![
        (day(year, 3, 10), 1020, 3400, 10_000),
        (day(year, 4, 15), 6000, 1020, 4_000),
        (day(year, 5, 15), 6400, 1020, 500),
        (day(year, 6, 20), 1020, 2260, 1_000),
    ];
    if year == 2019 {
        rows.insert(0, (day(year, 2, 1), 1020, 2800, 20_000));
    }
    rows
}

/// The opening of `year`, as other software books it.
pub fn opening(year: i32) -> Vec<Row> {
    let before = i64::from(year - 2019);
    let date = day(year, 1, 1);
    vec![
        (date, 1020, 9100, 20_000 + 6_500 * before),
        (date, 9100, 2260, 1_000 * before),
        (date, 9100, 2800, 20_000),
        (date, 9100, 2979, 5_500 * before),
    ]
}

fn result_moves(year: i32) -> Vec<Row> {
    let mut rows = vec![(day(year, 12, 31), 9200, 2979, 5_500)];
    if year < 2026 {
        rows.push((day(year + 1, 1, 1), 2979, 2970, 5_500));
    }
    rows
}

pub async fn empty() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1).sqlx_logging(false);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db
}

pub async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let found = account::Entity::find().filter(account::Column::Number.eq(number)).one(db).await.unwrap();
    match found {
        Some(a) => a.id,
        None => AccountService::create(db, number, &format!("Account {number}"), None, None, None, None).await.unwrap().id,
    }
}

pub async fn book(db: &DatabaseConnection, date: NaiveDate, debit: i32, credit: i32, amount: i64) -> String {
    let line = |account_id, d, c| JournalLineInput {
        account_id,
        debit_amount: d,
        credit_amount: c,
        description: None,
        vat_rate_id: None,
    };
    let lines = vec![
        line(account_id(db, debit).await, n(amount), Decimal::ZERO),
        line(account_id(db, credit).await, Decimal::ZERO, n(amount)),
    ];
    let text = format!("{debit} to {credit}");
    let (entry, _) = JournalService::create(db, date, &text, None, None, None, None, lines).await.unwrap();
    JournalService::post_entry(db, &entry.id).await.unwrap();
    entry.id
}

pub async fn build(kind: Books) -> DatabaseConnection {
    let db = empty().await;
    account_id(&db, 6400).await;
    if kind == Books::ImportedToday {
        import(&db).await;
        return db;
    }
    for year in YEARS {
        FiscalYearService::create(&db, &format!("FY {year}"), day(year, 1, 1), day(year, 12, 31)).await.unwrap();
    }
    for year in YEARS {
        let opens = matches!(kind, Books::ImportedBefore | Books::NativeWithOpenings) && year > 2019;
        let mut rows = if opens { opening(year) } else { Vec::new() };
        rows.extend(running(year));
        if kind == Books::ImportedBefore {
            rows.extend(result_moves(year).into_iter().filter(|r| r.0.month() == 12));
            if year > 2019 {
                rows.push((day(year, 1, 1), 2979, 2970, 5_500));
            }
        }
        for (date, debit, credit, amount) in rows.into_iter().filter(|r| r.3 != 0) {
            book(&db, date, debit, credit, amount).await;
        }
        if matches!(kind, Books::NativeClosed | Books::NativeWithOpenings) && year < 2026 {
            let found = fiscal_year::Entity::find().filter(fiscal_year::Column::StartDate.eq(day(year, 1, 1)));
            let found = found.one(&db).await.unwrap().unwrap();
            FiscalYearService::close(&db, &found.id, "user").await.unwrap();
        }
    }
    db
}

async fn import(db: &DatabaseConnection) {
    let mut file = String::from(
        "Id;Datum;Referenz;Soll;Haben;Beschreibung;Betrag;Buchungswährung;Umrechnungsfaktor;Betrag in Basiswährung;Währung in Basiswährung;MWST\n",
    );
    let mut id = 0;
    for year in YEARS {
        let mut rows = if year > 2019 { opening(year) } else { Vec::new() };
        rows.extend(running(year));
        rows.extend(result_moves(year));
        for (date, debit, credit, amount) in rows.into_iter().filter(|r| r.3 != 0) {
            id += 1;
            let date = date.format("%d.%m.%Y");
            file.push_str(&format!(
                "{id};{date};B{id};{debit} - A;{credit} - B;Text;{amount};CHF;1;{amount};CHF;\n"
            ));
        }
    }
    let job = ImportService::upload(db, "journal", "f", file.into_bytes(), None).await.unwrap();
    ImportService::preview(db, &job.id).await.unwrap();
    let job = ImportService::execute(db, &job.id).await.unwrap();
    assert_eq!(job.error_rows, Some(0), "{:?}", job.error_log);
}

use chrono::Datelike;
