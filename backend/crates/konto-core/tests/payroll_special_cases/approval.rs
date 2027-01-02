//! Approving and correcting are all or nothing, and happen once.

use crate::books::{chf, Books, YEAR};
use konto_core::services::payout_service::PayoutService;
use konto_core::services::payroll_correction::PayrollCorrectionService as Corrections;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_db::repository::payroll_correction_repo::PayrollCorrectionRepo;
use sea_orm::{ConnectionTrait, DbBackend, Statement};

async fn count(books: &Books, from: &str) -> i64 {
    let sql = format!("SELECT COUNT(*) AS n FROM {from}");
    let row = books.db.query_one(Statement::from_string(DbBackend::Sqlite, sql)).await.unwrap().unwrap();
    row.try_get("", "n").unwrap()
}

/// Removed with its database when the test ends.
struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// January approved, and books in a file.
async fn january() -> (Books, Folder) {
    let folder = Folder(std::env::temp_dir().join(format!("konto-test-{}", uuid::Uuid::new_v4())));
    std::fs::create_dir(&folder.0).unwrap();
    let books = Books::on_file(&folder.0.join("books.db")).await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.month(1).await;
    (books, folder)
}

async fn raise_january(books: &Books) -> Result<String, String> {
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), Some(chf("7000")), &[]).await.unwrap();
    let paid = rows[0].difference.payout_amount;
    Corrections::confirm(&books.db, YEAR, 1, "A", Some(chf("7000")), paid, &[], false, None, "user")
        .await
        .map(|made| made.id)
        .map_err(|e| e.to_string())
}

#[tokio::test]
async fn two_approvals_at_once_book_the_run_once() {
    let (books, _folder) = january().await;
    let (run, _) = books.calculate(2).await;
    let before = count(&books, "journal_entries").await;
    let (a, b) = tokio::join!(
        PayrollRunService::approve(&books.db, &run, "user"),
        PayrollRunService::approve(&books.db, &run, "user"),
    );
    assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
    let refused = a.err().or(b.err()).unwrap().to_string();
    assert!(refused.contains("approved"), "{refused}");
    assert_eq!(count(&books, "journal_entries").await, before + 1);
}

#[tokio::test]
async fn a_double_click_creates_one_correction() {
    let (books, _folder) = january().await;
    let (a, b) = tokio::join!(raise_january(&books), raise_january(&books));
    assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
    let refused = a.err().or(b.err()).unwrap();
    assert!(refused.contains("open correction"), "{refused}");
    assert_eq!(count(&books, "payroll_corrections").await, 1);
}

#[tokio::test]
async fn a_correction_is_settled_by_one_run_only() {
    let (books, _folder) = january().await;
    let id = raise_january(&books).await.unwrap();
    let (february, _) = books.calculate(2).await;
    let (march, _) = books.calculate(3).await;
    PayrollRunService::approve(&books.db, &february, "user").await.unwrap();
    let entries = count(&books, "journal_entries").await;
    let error = PayrollRunService::approve(&books.db, &march, "user").await.unwrap_err().to_string();
    assert!(error.contains("Calculate the run again"), "{error}");
    assert_eq!(count(&books, "journal_entries").await, entries);
    assert!(!PayrollCorrectionRepo::settle(&books.db, &id, &march, None).await.unwrap());
    assert!(!PayrollCorrectionRepo::delete_open(&books.db, &id).await.unwrap());
}

#[tokio::test]
async fn an_error_in_the_middle_leaves_no_trace() {
    let (books, _folder) = january().await;
    raise_january(&books).await.unwrap();
    let (run, _) = books.calculate(2).await;
    let entries = count(&books, "journal_entries").await;
    let lines = count(&books, "journal_lines").await;
    // Fails after the salary and correction entries are written.
    books.sql(
        "CREATE TRIGGER stop BEFORE UPDATE OF settled_run_id ON payroll_corrections \
         BEGIN SELECT RAISE(ABORT, 'stopped'); END",
    )
    .await;
    assert!(PayrollRunService::approve(&books.db, &run, "user").await.is_err());
    assert_eq!(count(&books, "journal_entries").await, entries);
    assert_eq!(count(&books, "journal_lines").await, lines);
    assert_eq!(count(&books, "payroll_corrections WHERE settled_run_id IS NOT NULL").await, 0);
    assert_eq!(PayrollRunService::get(&books.db, &run).await.unwrap().status, "calculated");
    assert!(PayoutService::generate_payouts(&books.db, &run).await.is_err());
    assert_eq!(count(&books, "payout_entries").await, 0);

    // A missing account, and then all is well.
    books.sql("DROP TRIGGER stop").await;
    books.sql("UPDATE accounts SET is_active = 0 WHERE number = 5000").await;
    assert!(PayrollRunService::approve(&books.db, &run, "user").await.is_err());
    assert_eq!(count(&books, "journal_entries").await, entries);
    books.sql("UPDATE accounts SET is_active = 1 WHERE number = 5000").await;
    PayrollRunService::approve(&books.db, &run, "user").await.unwrap();
    assert_eq!(count(&books, "journal_entries").await, entries + 2);
}

#[tokio::test]
async fn the_bookings_of_a_run_are_not_reversed_by_hand() {
    use konto_core::services::journal_service::JournalService;
    use konto_db::entities::journal_entry;
    use sea_orm::EntityTrait;

    let (books, _folder) = january().await;
    raise_january(&books).await.unwrap();
    let (run, _) = books.calculate(2).await;
    PayrollRunService::approve(&books.db, &run, "user").await.unwrap();
    // January's salary, February's and the settled correction.
    let entries = journal_entry::Entity::find().all(&books.db).await.unwrap();
    assert_eq!(entries.len(), 3);
    for entry in entries {
        let error = JournalService::reverse_by_hand(&books.db, &entry.id, "user").await.unwrap_err();
        assert!(error.to_string().contains("payroll run"), "{error}");
    }
}
