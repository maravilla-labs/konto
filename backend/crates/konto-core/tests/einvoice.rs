//! Received e-invoices: both XML syntaxes and the XML inside a PDF, and what
//! they turn into. All data is made up.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod einvoice_books;

use einvoice_books::{books, pdf_with, rows, storage, CII, UBL};
use konto_core::services::einvoice::{self, receive::receive};
use konto_core::services::expense_receipt_service::ExpenseReceiptService;
use konto_core::services::expense_service::ExpenseService;
use rust_decimal::Decimal;

#[test]
fn both_syntaxes_and_the_pdf_read_the_same() {
    for data in [UBL.as_bytes().to_vec(), CII.as_bytes().to_vec(), pdf_with(CII)] {
        let invoice = einvoice::read(&data).unwrap();
        assert_eq!((invoice.number.as_str(), invoice.currency.as_str()), ("RE-77", "EUR"));
        assert_eq!(invoice.seller.name, "Lieferant Beispiel GmbH");
        assert_eq!(invoice.seller.vat_id.as_deref(), Some("DE000000001"));
        assert_eq!(invoice.issue_date.to_string(), "2027-02-03");
        assert_eq!(invoice.gross_total, "172.50".parse::<Decimal>().unwrap());
        assert_eq!(invoice.taxes.len(), 2);
        assert_eq!(invoice.lines.len(), 2);
        assert_eq!(invoice.iban.as_deref(), Some("DE89370400440532013000"));
    }
    assert!(einvoice::read(b"<!DOCTYPE x [<!ENTITY a 'b'>]><Invoice/>").is_err());
    assert!(einvoice::read(b"<Order/>").is_err());
}

#[tokio::test]
async fn an_einvoice_becomes_an_expense_with_each_rate() {
    let db = books().await;
    let (storage, _folder) = storage("rates");
    let received = receive(&db, &storage, "rechnung.xml", CII.as_bytes(), "user").await.unwrap();
    assert_eq!(received.warnings, ["iban_unverified"]);
    // Once entered it is not entered again, in whichever syntax.
    assert!(receive(&db, &storage, "rechnung.xml", UBL.as_bytes(), "user").await.is_err());

    ExpenseService::approve(&db, &received.expense_id, Some("DE89370400440532013000"), "user").await.unwrap();
    let booked = rows(
        &db,
        "SELECT a.number || ' ' || CAST(printf('%.2f', l.debit_amount - l.credit_amount) AS TEXT) FROM journal_lines l \
         JOIN accounts a ON a.id = l.account_id ORDER BY a.number, l.debit_amount",
    )
    .await;
    assert_eq!(booked, ["1401 3.50", "1406 19.00", "3300 -172.50", "6300 50.00", "6300 100.00"]);
    // Booked in German books, its files stay; the expense cannot go either.
    let files = ExpenseReceiptService::list_by_expense(&db, &received.expense_id).await.unwrap();
    assert!(ExpenseReceiptService::delete(&db, &storage, &files[0].id).await.is_err());
    assert!(ExpenseService::delete(&db, &received.expense_id).await.is_err());
    ExpenseReceiptService::upload(&db, &storage, &received.expense_id, "more.pdf", b"%PDF-1.4", "application/pdf").await.unwrap();
    assert_eq!(ExpenseReceiptService::list_by_expense(&db, &received.expense_id).await.unwrap().len(), 2);
    let found = einvoice::receive::of_expense(&db, &storage, &received.expense_id).await.unwrap().unwrap();
    assert_eq!(found.number, "RE-77");
}
