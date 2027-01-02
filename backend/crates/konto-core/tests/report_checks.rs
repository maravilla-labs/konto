//! Fiscal years that share days, and open items against the ledger. Invented books.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod report_years_books;

use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::report_service::ReportService;
use konto_core::services::{fiscal_year_overlap, open_reconciliation};
use konto_db::entities::*;
use report_years_books::*;
use sea_orm::*;

async fn year(db: &DatabaseConnection, y: i32) -> Result<fiscal_year::Model, konto_common::error::AppError> {
    FiscalYearService::create(db, &format!("FY {y}"), day(y, 1, 1), day(y, 12, 31)).await
}

#[tokio::test]
async fn fiscal_years_do_not_overlap_and_a_wrong_end_can_be_corrected() {
    let db = empty().await;
    let first = year(&db, 2019).await.unwrap();
    // As an earlier version let it be saved: two years too long.
    db.execute_unprepared("UPDATE fiscal_years SET end_date = '2021-12-31'").await.unwrap();
    assert!(year(&db, 2020).await.unwrap_err().to_string().contains("overlap"));
    let mut long: fiscal_year::ActiveModel = fiscal_year::Entity::find_by_id(&first.id).one(&db).await.unwrap().unwrap().into();
    long.end_date = Set(day(2019, 12, 31));
    long.clone().update(&db).await.unwrap();
    let second = year(&db, 2020).await.unwrap();
    long.end_date = Set(day(2021, 12, 31));
    long.update(&db).await.unwrap();
    let found = fiscal_year_overlap::all(&db).await.unwrap();
    assert_eq!((found.len(), found[0].from, found[0].to), (1, day(2020, 1, 1), day(2020, 12, 31)));

    // A name can still be changed, dates must not overlap.
    let rename = FiscalYearService::update(&db, &first.id, Some("First".into()), None, None).await;
    assert_eq!(rename.unwrap().name, "First");
    assert!(FiscalYearService::update(&db, &first.id, None, None, Some(day(2020, 6, 30))).await.is_err());
    assert!(FiscalYearService::update(&db, &second.id, None, Some(day(2019, 6, 1)), None).await.is_err());

    // Closed with the wrong end: only the end moves back, and nothing gets lost.
    book(&db, day(2020, 3, 1), 1020, 3400, 100).await;
    book(&db, day(2021, 3, 1), 1020, 3400, 100).await;
    db.execute_unprepared("UPDATE fiscal_years SET status = 'closed' WHERE name = 'First'").await.unwrap();
    let end = |d| FiscalYearService::update(&db, &first.id, None, None, Some(d));
    let refusal = end(day(2019, 12, 31)).await.unwrap_err().to_string();
    assert!(refusal.contains("closed fiscal year"), "an open year would take the booking: {refusal}");
    assert!(end(day(2019, 6, 30)).await.is_err(), "only the overlapping days are released");
    assert!(end(day(2022, 12, 31)).await.is_err());
    year(&db, 2021).await.unwrap_err();
    assert!(FiscalYearService::update(&db, &first.id, Some("Other".into()), None, None).await.is_err());
    // A closed year takes the booking of 2020; the one of 2021 has none.
    db.execute_unprepared("UPDATE fiscal_years SET status = 'closed' WHERE name = 'FY 2020'").await.unwrap();
    assert!(end(day(2019, 12, 31)).await.is_err());
    db.execute_unprepared("DELETE FROM journal_lines; DELETE FROM journal_entries WHERE date > '2020-12-31'").await.unwrap();
    assert_eq!(end(day(2019, 12, 31)).await.unwrap().end_date, day(2019, 12, 31));
    assert!(fiscal_year_overlap::all(&db).await.unwrap().is_empty());
    assert!(end(day(2019, 6, 30)).await.is_err(), "a closed year without overlap stays as it is");
    year(&db, 2021).await.unwrap();
}

#[tokio::test]
async fn a_year_that_overlaps_does_not_change_the_result_of_the_running_year() {
    let db = build(Books::Native).await;
    db.execute_unprepared("UPDATE fiscal_years SET end_date = '2022-12-31' WHERE name = 'FY 2020'").await.unwrap();
    let sheet = ReportService::balance_sheet(&db, day(2022, 12, 31)).await.unwrap();
    let result = sheet.equity.iter().find(|r| r.account_number == 2979).unwrap().balance;
    assert_eq!(result, n(5_500));
}

#[tokio::test]
async fn the_difference_to_the_ledger_has_causes() {
    let db = empty().await;
    year(&db, 2026).await.unwrap();
    // Booked by hand, as an imported journal: 900 owed by customers, 250 to suppliers.
    book(&db, day(2026, 2, 1), 1100, 3400, 1_000).await;
    book(&db, day(2026, 3, 1), 1020, 1100, 100).await;
    book(&db, day(2026, 4, 1), 6000, 2000, 250).await;
    let r = open_reconciliation::reconcile(&db, true).await.unwrap().unwrap();
    assert_eq!((r.ledger, r.list, r.difference), (n(900), n(0), n(900)));
    assert_eq!((r.without_document.total, r.without_document.count), (n(900), 2));
    let p = open_reconciliation::reconcile(&db, false).await.unwrap().unwrap();
    assert_eq!((p.ledger, p.difference, p.without_document.total), (n(250), n(250), n(250)));
}

#[tokio::test]
async fn a_closed_year_stays_locked_when_an_open_year_overlaps_it() {
    let db = empty().await;
    year(&db, 2019).await.unwrap();
    year(&db, 2020).await.unwrap();
    let entry = book(&db, day(2019, 6, 1), 1020, 3400, 100).await;
    // The open first year was saved a year too long; the second is closed.
    db.execute_unprepared("UPDATE fiscal_years SET end_date = '2020-12-31' WHERE name = 'FY 2019'").await.unwrap();
    db.execute_unprepared("UPDATE fiscal_years SET status = 'closed' WHERE name = 'FY 2020'").await.unwrap();
    let lines = JournalService::get_by_id(&db, &entry).await.unwrap().1;
    let copy = lines
        .into_iter()
        .map(|l| JournalLineInput {
            account_id: l.account_id,
            debit_amount: l.debit_amount,
            credit_amount: l.credit_amount,
            description: None,
            vat_rate_id: None,
        })
        .collect();
    let refused = JournalService::create(&db, day(2020, 3, 1), "Late", None, None, None, None, copy).await;
    assert!(refused.unwrap_err().to_string().contains("closed"));
}
