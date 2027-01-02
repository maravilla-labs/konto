//! Files from strangers, and who gets the money. All data is made up.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod einvoice_books;

use einvoice_books::{books, pdf_with, rows, storage, CII};
use konto_core::services::einvoice::{self, receive};
use konto_core::services::expense_payment_service::ExpensePaymentService;
use konto_core::services::expense_service::ExpenseService;
use lopdf::{dictionary, Document, Object, Stream};
use sea_orm::ConnectionTrait;
use std::time::Instant;

const OTHER_IBAN: &str = "DE02120300000000202051";

fn refused(data: &[u8]) -> String {
    let started = Instant::now();
    let error = einvoice::read(data).expect_err("refused").to_string();
    assert!(started.elapsed().as_secs() < 20, "{error}");
    error
}

fn saved(mut doc: Document) -> Vec<u8> {
    let pages = doc.add_object(dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

#[test]
fn hostile_xml_is_refused() {
    let entity = "<!DOCTYPE i [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><Invoice><ID>&x;</ID></Invoice>";
    refused(entity.as_bytes());
    let laughs = "<!DOCTYPE i [<!ENTITY a \"ha\"><!ENTITY b \"&a;&a;&a;&a;\">]><Invoice>&b;</Invoice>";
    refused(laughs.as_bytes());
    refused(b"<Invoice><ID>&undeclared;</ID></Invoice>");
    refused("<a>".repeat(100_000).as_bytes());
    assert!(refused(&vec![b' '; 11 * 1024 * 1024]).contains("too large"));
    assert!(refused(format!("<Invoice>{}</Invoice>", " ".repeat(6 * 1024 * 1024)).as_bytes()).contains("too large"));
    refused(format!("<Invoice>{}</Invoice>", "<a/>".repeat(300_000)).as_bytes());
    // Numbers that would overflow a sum are no amounts.
    refused(CII.replace("172.50", "79228162514264337593543950335").as_bytes());
}

#[test]
fn a_pdf_that_unpacks_to_too_much_is_refused() {
    let bomb = " ".repeat(200 * 1024 * 1024);
    let data = pdf_with(&bomb);
    assert!(data.len() < 1024 * 1024);
    assert!(refused(&data).contains("too much"));

    // Also inside an object stream, which is unpacked while loading.
    let mut doc = Document::with_version("1.7");
    let padding = " ".repeat(20 * 1024 * 1024);
    let content = format!("100 0 <<>>{padding}");
    let mut stream = Stream::new(dictionary! { "Type" => "ObjStm", "N" => 1, "First" => 6 }, content.into_bytes());
    stream.compress().unwrap();
    doc.add_object(stream);
    refused(&saved(doc));

    let mut doc = Document::with_version("1.7");
    for _ in 0..700 {
        doc.add_object(Stream::new(dictionary! {}, b"x".to_vec()));
    }
    assert!(refused(&saved(doc)).contains("too many"));
}

#[test]
fn broken_pdfs_are_refused() {
    let whole = pdf_with(CII);
    for end in [5, 40, whole.len() / 2, whole.len() - 20] {
        let _ = einvoice::read(&whole[..end]);
    }
    refused(b"%PDF-1.7\nnothing here");
    let mut noise = b"%PDF-1.7\n".to_vec();
    noise.extend((0..100_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8));
    refused(&noise);
    refused(format!("%PDF-1.7\n1 0 obj\n{}", "[".repeat(100_000)).as_bytes());
}

#[test]
fn markup_in_names_stays_text() {
    let hostile = CII
        .replace("Lieferant Beispiel GmbH", "&lt;script&gt;alert(1)&lt;/script&gt;")
        .replace("Regal", "=HYPERLINK(&quot;x&quot;)");
    let invoice = einvoice::read(hostile.as_bytes()).unwrap();
    assert_eq!(invoice.seller.name, "<script>alert(1)</script>");
    let long = einvoice::read(CII.replace("Regal", &"x".repeat(100_000)).as_bytes()).unwrap();
    assert_eq!(long.lines[0].name.len(), 300);
}

#[tokio::test]
async fn amounts_that_do_not_add_up_are_warned_about() {
    let db = books().await;
    let (store, _folder) = storage("sum");
    let wrong = CII.replace("<ram:GrandTotalAmount>172.50", "<ram:GrandTotalAmount>999.00");
    let received = receive::receive(&db, &store, "a.xml", wrong.as_bytes(), "user").await.unwrap();
    assert!(received.warnings.contains(&"totals_differ"));
    let negative = CII.replace("RE-77", "RE-78").replace("<ram:BasisAmount>50.00", "<ram:BasisAmount>-50.00");
    assert!(receive::receive(&db, &store, "b.xml", negative.as_bytes(), "user").await.is_err());
}

#[tokio::test]
async fn an_unknown_iban_waits_for_a_person() {
    let db = books().await;
    let (store, _folder) = storage("iban");
    // A supplier nobody knows.
    let first = receive::receive(&db, &store, "a.xml", CII.as_bytes(), "user").await.unwrap();
    assert!(first.warnings.contains(&"iban_unverified"), "{:?}", first.warnings);
    let id = first.expense_id;
    ExpenseService::approve(&db, &id, Some("DE89370400440532013000"), "user").await.unwrap();
    let open = ExpensePaymentService::list_open(&db).await.unwrap();
    assert_eq!(open[0].payment.as_ref().err().map(|p| p.code()), Some("iban_unconfirmed"));
    let bank = rows(&db, "SELECT id FROM accounts WHERE number = 1800").await.remove(0);
    let day = chrono::NaiveDate::from_ymd_opt(2027, 2, 10).unwrap();
    assert!(ExpenseService::pay(&db, &id, &bank, day, None, "user").await.is_err());
    assert!(receive::confirm_iban(&db, &id, OTHER_IBAN, "user").await.is_err());
    receive::confirm_iban(&db, &id, "DE89 3704 0044 0532 0130 00", "user").await.unwrap();
    assert!(ExpensePaymentService::list_open(&db).await.unwrap()[0].payment.is_ok());
    assert_eq!(rows(&db, "SELECT COALESCE(iban, '-') FROM contacts").await, ["-"]);

    // The same IBAN again is known from the confirmed bill.
    let next = receive::receive(&db, &store, "b.xml", CII.replace("RE-77", "RE-78").as_bytes(), "user").await.unwrap();
    assert!(!next.warnings.contains(&"iban_unverified"), "{:?}", next.warnings);

    // A stored IBAN decides.
    db.execute_unprepared(&format!("UPDATE contacts SET iban = '{OTHER_IBAN}'")).await.unwrap();
    let differs = receive::receive(&db, &store, "c.xml", CII.replace("RE-77", "RE-79").as_bytes(), "user").await.unwrap();
    assert!(differs.warnings.contains(&"iban_differs"), "{:?}", differs.warnings);

    // The name of a known supplier, another VAT ID and IBAN.
    let forged = CII.replace("RE-77", "RE-80").replace("DE000000001", "DE999999999").replace("DE89370400440532013000", OTHER_IBAN);
    let forged = receive::receive(&db, &store, "d.xml", forged.as_bytes(), "user").await.unwrap();
    assert!(forged.warnings.contains(&"vat_id_differs") && forged.warnings.contains(&"iban_unverified"));
    assert_eq!(rows(&db, "SELECT CAST(COUNT(*) AS TEXT) FROM contacts").await, ["2"]);

    // Found by name only: said so.
    let unnamed = CII.replace("RE-77", "RE-81").replace("<ram:ID schemeID=\"VA\">DE000000001</ram:ID>", "");
    let unnamed = receive::receive(&db, &store, "e.xml", unnamed.as_bytes(), "user").await.unwrap();
    assert!(unnamed.warnings.contains(&"supplier_by_name"), "{:?}", unnamed.warnings);
}

/// A confirmation covers one IBAN: whatever changes it later needs a new one.
#[tokio::test]
async fn a_confirmation_is_bound_to_its_iban() {
    let db = books().await;
    let (store, _folder) = storage("bound");
    let received = receive::receive(&db, &store, "a.xml", CII.as_bytes(), "user").await.unwrap();
    let id = received.expense_id;
    ExpenseService::approve(&db, &id, Some("DE89370400440532013000"), "user").await.unwrap();
    // Nobody confirmed it, so a later bill with it is not trusted either.
    let again = CII.replace("RE-77", "RE-78");
    let again = receive::receive(&db, &store, "b.xml", again.as_bytes(), "user").await.unwrap();
    assert!(again.warnings.contains(&"iban_unverified"));
    receive::confirm_iban(&db, &id, "DE89370400440532013000", "user").await.unwrap();

    ExpensePaymentService::set_details(&db, &id, Some(OTHER_IBAN), None).await.unwrap();
    let bank = rows(&db, "SELECT id FROM accounts WHERE number = 1800").await.remove(0);
    let day = chrono::NaiveDate::from_ymd_opt(2027, 2, 10).unwrap();
    assert!(ExpenseService::pay(&db, &id, &bank, day, None, "user").await.is_err());
    let open = ExpensePaymentService::list_open(&db).await.unwrap();
    assert_eq!(open[0].payment.as_ref().err().map(|p| p.code()), Some("iban_unconfirmed"));
    receive::confirm_iban(&db, &id, OTHER_IBAN, "user").await.unwrap();

    // Also when it is changed behind the screens' back.
    db.execute_unprepared("UPDATE expenses SET payee_iban = 'DE89370400440532013000'").await.unwrap();
    assert!(ExpenseService::pay(&db, &id, &bank, day, None, "user").await.is_err());
}

#[test]
fn a_pdf_is_looked_over_before_it_is_parsed() {
    let whole = pdf_with(CII);
    let with = |extra: &str| [whole.as_slice(), extra.as_bytes()].concat();
    assert!(refused(&with("\ntrailer << /Encr#79pt 9 0 R >>")).contains("encrypted"));
    assert!(refused(&with("\n1 0 obj << /W [1 2 1] /Size 90000000 >> stream\n")).contains("too many"));
    assert!(refused(&with("\n1 0 obj << /Type /XRef /Index [0 90000000] >> stream\n")).contains("too many"));
    assert!(refused(&with(&"\n1 0 obj <<>> endobj".repeat(30_000))).contains("too many"));

    // Each stream is small enough, all of them together are not.
    let mut doc = Document::with_version("1.7");
    for _ in 0..60 {
        let mut stream = Stream::new(dictionary! {}, vec![b' '; 1024 * 1024]);
        stream.compress().unwrap();
        doc.add_object(stream);
    }
    assert!(refused(&saved(doc)).contains("too much"));

    let many: String = (0..100).map(|i| format!(" a{i}=\"\"")).collect();
    refused(format!("<Invoice{many}/>").as_bytes());
    refused(format!("<Invoice>{}</Invoice>", "<a b=\"\" c=\"\" d=\"\"/>".repeat(100_000)).as_bytes());
}
