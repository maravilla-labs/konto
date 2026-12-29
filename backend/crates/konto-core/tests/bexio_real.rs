//! Runs every importer against a folder of real bexio exports.
//!
//! Skipped unless `KONTO_BEXIO_DIR` names the folder. Files are read in place
//! into an in-memory database. With `KONTO_BEXIO_OUT` the resulting reports are
//! written there as CSV, to be compared with an independent calculation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::{Datelike, NaiveDate};
use konto_core::import::import_service::ImportService;
use konto_core::services::report_service::ReportService;
use konto_db::entities::{contact, import_job, journal_entry, journal_line, project, time_entry};
use konto_migration::Migrator;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;
use std::path::{Path, PathBuf};

fn find(dir: &Path, part: &str, ext: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let name = p.file_name().unwrap().to_string_lossy().to_lowercase();
            name.contains(part) && name.ends_with(ext)
        })
}

async fn run(db: &DatabaseConnection, kind: &str, file: &Path) -> import_job::Model {
    let data = std::fs::read(file).unwrap();
    let job = ImportService::upload(db, kind, "file", data, None).await.unwrap();
    ImportService::preview(db, &job.id).await.unwrap();
    let job = ImportService::execute(db, &job.id).await.unwrap();
    println!(
        "\n== {kind}: read {:?}, imported {:?}, errors {:?}",
        job.total_rows, job.imported_rows, job.error_rows
    );
    let log: Vec<String> =
        serde_json::from_str(job.error_log.as_deref().unwrap_or("[]")).unwrap();
    log.iter().for_each(|l| println!("   {l}"));
    job
}

async fn write_reports(db: &DatabaseConnection, out: &Path) {
    let (mut tb, mut pl, mut vat) = (String::new(), String::new(), String::new());
    for year in 2018..=chrono::Utc::now().year() {
        let from = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        let to = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
        for r in ReportService::trial_balance(db, Some(to)).await.unwrap() {
            tb += &format!("{year},{},{}\n", r.account_number, r.balance);
        }
        let p = ReportService::profit_loss(db, from, to).await.unwrap();
        let i = ReportService::swiss_income_statement(db, from, to).await.unwrap();
        assert_eq!(i.subtotals.net_result, p.net_income, "income statement {year}");
        let s = ReportService::swiss_balance_sheet(db, to).await.unwrap();
        let b = ReportService::balance_sheet(db, to).await.unwrap();
        pl += &format!(
            "{year},{},{},{},{},{}\n",
            p.net_income, s.total_assets, s.total_liabilities, b.total_assets, b.total_liabilities_equity
        );
        let v = ReportService::vat_report(db, from, to).await.unwrap();
        for (side, e) in v.output_entries.iter().map(|e| ("out", e)).chain(v.input_entries.iter().map(|e| ("in", e))) {
            vat += &format!("{year},{side},{},{},{},{}\n", e.vat_code, e.rate, e.taxable_amount, e.vat_amount);
        }
    }
    std::fs::write(out.join("tb.csv"), tb).unwrap();
    std::fs::write(out.join("pl.csv"), pl).unwrap();
    std::fs::write(out.join("vat.csv"), vat).unwrap();
}

#[tokio::test]
async fn real_exports_import_completely_and_only_once() {
    let Some(dir) = std::env::var_os("KONTO_BEXIO_DIR").map(PathBuf::from) else { return };
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1).sqlx_logging(false);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();

    let files = [
        ("contacts", find(&dir, "bexio_export", ".csv")),
        ("projects", find(&dir, "bexio_export", ".xlsx")),
        ("time_entries", find(&dir, "bexio-export", ".csv")),
        ("journal", find(&dir, "journal", ".xlsx")),
    ];
    for (kind, file) in &files {
        run(&db, kind, file.as_deref().unwrap_or_else(|| panic!("no {kind} file"))).await;
    }

    let drafts = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.ne("posted"))
        .count(&db)
        .await
        .unwrap();
    println!("\nentries not posted: {drafts}");
    let before = counts(&db).await;
    if let Some(out) = std::env::var_os("KONTO_BEXIO_OUT") {
        write_reports(&db, Path::new(&out)).await;
    }

    println!("\n---- second run ----");
    for (kind, file) in &files {
        run(&db, kind, file.as_deref().unwrap()).await;
    }
    println!("\nrows (contacts, projects, time, entries, lines) {before:?} -> {:?}", counts(&db).await);
    assert_eq!(drafts, 0);
    assert_eq!(before, counts(&db).await, "a second import must add nothing");
}

async fn counts(db: &DatabaseConnection) -> [u64; 5] {
    [
        contact::Entity::find().count(db).await.unwrap(),
        project::Entity::find().count(db).await.unwrap(),
        time_entry::Entity::find().count(db).await.unwrap(),
        journal_entry::Entity::find().count(db).await.unwrap(),
        journal_line::Entity::find().count(db).await.unwrap(),
    ]
}
