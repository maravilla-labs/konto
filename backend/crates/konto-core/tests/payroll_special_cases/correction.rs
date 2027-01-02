//! Correcting an approved month.

use crate::books::{chf, Books, YEAR};
use konto_db::entities::journal_entry::Entity as JournalEntry;
use konto_db::entities::journal_line::Entity as JournalLine;
use sea_orm::EntityTrait;
use konto_core::services::lohnausweis_service::LohnausweisService;
use konto_core::services::payroll_correction::PayrollCorrectionService as Corrections;
use konto_core::services::payroll_run_service::PayrollRunService;

async fn two_months() -> Books {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.months(1..=2).await;
    books
}

#[tokio::test]
async fn the_difference_is_paid_with_the_next_salary() {
    let books = two_months().await;
    // Nothing differs while the data is the same.
    assert!(Corrections::preview(&books.db, YEAR, 1, None, None, &[]).await.unwrap().is_empty());
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), Some(chf("7000")), &[]).await.unwrap();
    let row = &rows[0];
    assert_eq!(row.old.gross_salary, chf("6000"));
    assert_eq!(row.difference.gross_salary, chf("1000"));
    assert!(row.notices.iter().any(|n| n.code == "correction_report"));
    let paid = row.difference.payout_amount;

    // Only the figures that were shown are confirmed.
    let other = Corrections::confirm(&books.db, YEAR, 1, "A", Some(chf("7000")), paid + chf("1"), &[], false, None, "u").await;
    assert!(other.is_err());
    Corrections::confirm(&books.db, YEAR, 1, "A", Some(chf("7000")), paid, &[], false, None, "u").await.unwrap();

    let march = books.month(3).await;
    assert_eq!(march.line.gross_salary, chf("6000"));
    assert_eq!(march.details.corrections.len(), 1);
    assert_eq!(march.line.payout_amount, march.line.net_salary + paid);
    let all = Corrections::list(&books.db).await.unwrap();
    assert!(all[0].settled_run_id.is_some());
    assert!(Corrections::delete(&books.db, &all[0].id).await.is_err());
    // April does not pay it again.
    let april = books.month(4).await;
    assert_eq!(april.line.payout_amount, april.line.net_salary);

    let certificate = LohnausweisService::get_for_employee(&books.db, YEAR, "A").await.unwrap();
    assert_eq!(certificate.total_gross, chf("25000"));

    // The month now counts as corrected: nothing is left to do.
    let again = Corrections::preview(&books.db, YEAR, 1, Some("A"), None, &[]).await.unwrap();
    assert!(again[0].difference.is_zero(), "{:?}", again[0].difference);

    let source = konto_core::services::pdf_payslip::PdfPayslipService::source(&books.db, &runs(&books, 3).await, "A")
        .await
        .unwrap();
    assert!(source.contains("01/2027"));

    // The salary entry and one for the correction, on the right accounts.
    assert_eq!(salary_expense(&books, "PAYROLL-CORR-01/2027").await, chf("1000"));
}

async fn salary_expense(books: &Books, reference: &str) -> rust_decimal::Decimal {
    let entries = JournalEntry::find().all(&books.db).await.unwrap();
    let entry = entries.into_iter().find(|e| e.reference.as_deref() == Some(reference)).expect("entry");
    let lines = JournalLine::find().all(&books.db).await.unwrap();
    lines.iter()
        .filter(|l| l.journal_entry_id == entry.id && l.account_id == "acct-5000")
        .map(|l| l.debit_amount - l.credit_amount)
        .sum()
}

async fn runs(books: &Books, month: i32) -> String {
    PayrollRunService::list(&books.db).await.unwrap().into_iter()
        .find(|r| r.period_month == month)
        .unwrap()
        .id
}

#[tokio::test]
async fn too_much_paid_is_taken_back_also_from_somebody_who_left() {
    let books = two_months().await;
    books.set("A", "employment_end = '2027-02-28', status = 'terminated'").await;
    let rows = Corrections::preview(&books.db, YEAR, 2, Some("A"), Some(chf("5000")), &[]).await.unwrap();
    let back = rows[0].difference.payout_amount;
    assert!(back < chf("0"));
    assert!(rows[0].notices.iter().any(|n| n.code == "correction_refund"));
    Corrections::confirm(&books.db, YEAR, 2, "A", Some(chf("5000")), back, &[], false, None, "u").await.unwrap();
    let march = books.month(3).await;
    assert_eq!(march.line.gross_salary, chf("0"));
    assert_eq!(march.line.payout_amount, back);
    assert!(march.details.notices.iter().any(|n| n.code == "employee_owes"));
    let certificate = LohnausweisService::get_for_employee(&books.db, YEAR, "A").await.unwrap();
    assert_eq!(certificate.total_gross, chf("11000"));
    assert_eq!(certificate.months_worked, 2);
}

#[tokio::test]
async fn a_run_calculated_before_a_correction_was_removed_is_not_approved() {
    let books = two_months().await;
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), Some(chf("6500")), &[]).await.unwrap();
    let paid = rows[0].difference.payout_amount;
    let made = Corrections::confirm(&books.db, YEAR, 1, "A", Some(chf("6500")), paid, &[], false, None, "u").await.unwrap();
    let (run, _) = books.calculate(3).await;
    Corrections::delete(&books.db, &made.id).await.unwrap();
    assert!(PayrollRunService::approve(&books.db, &run, "u").await.is_err());
}

#[tokio::test]
async fn a_month_is_corrected_with_its_own_rates_and_data() {
    let books = two_months().await;
    // Later: other rates for the year, a child and a withholding tax rate.
    books.rules("ahv_iv_eo_rate_employee = 9").await;
    books.set("A", "has_children = 1, number_of_children = 1, child_allowance_amount = 215, \
                    gross_monthly_salary = 8000").await;
    assert!(Corrections::preview(&books.db, YEAR, 1, None, None, &[]).await.unwrap().is_empty());
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), None, &[]).await.unwrap();
    let codes: Vec<&str> = rows[0].changes.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(codes, ["salary", "children", "children", "rates"]);
    assert_eq!((rows[0].changes[0].then.as_str(), rows[0].changes[0].now.as_str()), ("6000", "8000"));
    assert!(rows[0].changes.iter().all(|c| !c.applied));
    assert!(rows[0].rates_to_confirm.is_none());

    // The child was there already in January: only that is taken from today.
    let today = vec!["children".to_string()];
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), None, &today).await.unwrap();
    assert_eq!(rows[0].difference.child_allowance, chf("215"));
    assert_eq!(rows[0].difference.gross_salary, chf("0"));
    assert_eq!(rows[0].difference.ahv_employee, chf("0"));
}

#[tokio::test]
async fn an_older_run_asks_to_confirm_the_rates() {
    let books = two_months().await;
    books.sql("UPDATE payroll_run_lines SET basis = NULL, details = NULL").await;
    let rows = Corrections::preview(&books.db, YEAR, 1, Some("A"), Some(chf("7000")), &[]).await.unwrap();
    assert!(rows[0].rates_to_confirm.as_deref().is_some_and(|r| r.contains("AHV/IV/EO")));
    let paid = rows[0].difference.payout_amount;
    let salary = Some(chf("7000"));
    let unseen = Corrections::confirm(&books.db, YEAR, 1, "A", salary, paid, &[], false, None, "u").await;
    assert!(unseen.unwrap_err().to_string().contains("rates"));
    Corrections::confirm(&books.db, YEAR, 1, "A", salary, paid, &[], true, None, "u").await.unwrap();
}
