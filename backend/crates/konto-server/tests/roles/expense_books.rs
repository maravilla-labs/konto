//! Expense records made from bookings that exist: nothing is booked, each entry
//! belongs to one record, and letting go of a record books nothing either.

use axum::http::Method;
use sea_orm::{ConnectionTrait, EntityTrait};
use serde_json::{Value, json};

use crate::bank::Bank;
use crate::correction::{post, refused};
use crate::harness::*;

/// A posted entry: (account, debit, credit, VAT code).
async fn booked(bank: &Bank, date: &str, text: &str, reference: &str, lines: &[(&str, &str, &str, bool)]) -> String {
    let mut all = Vec::new();
    for (account, debit, credit, vat) in lines {
        let mut line = json!({ "account_id": bank.ledger(account).await, "debit_amount": debit, "credit_amount": credit });
        if *vat {
            line["vat_rate_id"] = json!("vat-vm81");
        }
        all.push(line);
    }
    let reference = Some(reference).filter(|r| !r.is_empty());
    let body = json!({ "date": date, "description": text, "reference": reference, "lines": all });
    let made = post(bank, "/journal", body).await;
    let id = made["entry"]["id"].as_str().or(made["id"].as_str()).unwrap().to_string();
    post(bank, &format!("/journal/{id}/post"), json!({})).await;
    id
}

async fn get(bank: &Bank, path: &str) -> Value {
    let (status, answer) = bank.app.call(ADMIN, Method::GET, path, None).await;
    assert!(status.is_success(), "{path}: {answer}");
    answer
}

async fn entries(bank: &Bank) -> usize {
    konto_db::entities::journal_entry::Entity::find().all(&bank.app.state.db).await.unwrap().len()
}

fn row<'a>(list: &'a Value, entry: &str) -> &'a Value {
    list["items"].as_array().unwrap().iter().find(|i| i["entry_id"] == entry).unwrap_or_else(|| panic!("{entry}: {list}"))
}

/// Previews, then creates with the total the preview says.
async fn record(bank: &Bank, items: Value) -> Vec<String> {
    let plan = post(bank, "/expenses/unrecorded/preview", json!({ "items": items })).await;
    let made = post(bank, "/expenses/unrecorded", json!({ "items": items, "expected_total": plan["total"] })).await;
    made["expense_ids"].as_array().unwrap().iter().map(|i| i.as_str().unwrap().into()).collect()
}

#[test]
fn bookings_become_records_without_booking_anything() {
    run(|| async {
        let bank = Bank::open().await;
        let supplier = bank.app.create(ADMIN, "/contacts", json!({ "contact_type": "company", "name1": "Muster Papier AG" })).await;
        // Paid from the bank at once, with VAT.
        let direct = booked(&bank, "2031-02-01", "Muster Papier AG paper", "",
            &[("6500", "100", "0", true), ("1170", "8.10", "0", false), ("1020", "0", "108.10", false)]).await;
        // Owed first, paid later.
        let owed = booked(&bank, "2031-02-03", "Muster Papier AG toner", "R-7",
            &[("6500", "200", "0", false), ("2000", "0", "200", false)]).await;
        let paid = booked(&bank, "2031-02-20", "Payment R-7", "",
            &[("2000", "200", "0", false), ("1020", "0", "200", false)]).await;
        // VAT as an entry of its own.
        let split = booked(&bank, "2031-03-01", "Chairs", "R-9", &[("1521", "300", "0", true), ("2000", "0", "300", false)]).await;
        let tax = booked(&bank, "2031-03-01", "Chairs", "R-9", &[("1170", "24.30", "0", false), ("2000", "0", "24.30", false)]).await;
        // Not purchases, or taken back, or hidden.
        let wrong = booked(&bank, "2031-03-02", "Typo", "", &[("6500", "55", "0", false), ("1020", "0", "55", false)]).await;
        post(&bank, &format!("/journal/{wrong}/reverse"), json!({})).await;
        booked(&bank, "2031-03-03", "Twice", "", &[("6500", "66", "0", false), ("1020", "0", "66", false)]).await;
        booked(&bank, "2031-03-04", "Storno Twice", "", &[("1020", "66", "0", false), ("6500", "0", "66", false)]).await;
        booked(&bank, "2031-03-05", "Move", "", &[("6510", "10", "0", false), ("6500", "0", "10", false)]).await;
        booked(&bank, "2031-03-06", "Salary March", "", &[("5000", "4000", "0", false), ("1020", "0", "4000", false)]).await;

        let before = entries(&bank).await;
        let list = get(&bank, "/expenses/unrecorded").await;
        assert_eq!((list["total"].as_u64(), list["hidden_salaries"].as_u64()), (Some(3), Some(1)), "{list}");
        assert_eq!(get(&bank, "/expenses/unrecorded?salaries=true").await["total"], 4);
        let first = row(&list, &direct);
        assert_eq!((first["amount"].as_str(), first["vat_amount"].as_str(), first["vat_rate_id"].as_str()),
            (Some("100"), Some("8.1"), Some("vat-vm81")), "{first}");
        assert_eq!((first["payment"].as_str(), first["contact_id"].as_str()), (Some("direct"), Some(supplier.as_str())));
        assert_eq!(row(&list, &owed)["payments"][0]["entry_id"], paid.as_str());
        let chairs = row(&list, &split);
        assert_eq!((chairs["total"].as_str(), &chairs["vat_entry_ids"][0]), (Some("324.3"), &json!(tax)), "{chairs}");

        let unsure = refused(&bank, "/expenses/unrecorded/preview", json!({ "items": [{ "entry_id": owed }] })).await;
        assert!(unsure.contains("paid or still open"), "{unsure}");
        let items = json!([
            { "entry_id": direct, "contact_id": supplier },
            { "entry_id": owed, "status": "paid", "payment_entry_id": paid },
            { "entry_id": split, "status": "open" },
        ]);
        refused(&bank, "/expenses/unrecorded", json!({ "items": items, "expected_total": "1" })).await;
        let made = record(&bank, items.clone()).await;
        assert_eq!(entries(&bank).await, before, "nothing was booked");
        assert_eq!(get(&bank, "/expenses/unrecorded").await["total"], 0);
        refused(&bank, "/expenses/unrecorded/preview", json!({ "items": items })).await;

        let one = get(&bank, &format!("/expenses/{}", made[1])).await;
        assert_eq!((one["status"].as_str(), one["from_books"].as_bool()), (Some("paid"), Some(true)));
        assert_eq!((one["journal_entry_id"].as_str(), one["payment_journal_entry_id"].as_str()),
            (Some(owed.as_str()), Some(paid.as_str())));
        let open = get(&bank, "/expense-payments").await;
        assert_eq!(open.to_string().matches("\"expense_id\"").count().max(open.as_array().map_or(0, Vec::len)), 1, "{open}");

        // The entry stays while a record stands for it, and "Correct" refuses.
        let why = refused(&bank, &format!("/journal/{direct}/reverse"), json!({})).await;
        assert!(why.contains("entry_has_expense_record"), "{why}");
        let why = refused(&bank, &format!("/expenses/{}/correction/preview", made[0]), json!({ "amount": "1" })).await;
        assert!(why.contains("booked nothing"), "{why}");
        // A second record for the same entry is not possible, whatever writes it.
        let twice = bank.app.state.db.execute_unprepared(&format!(
            "INSERT INTO expense_book_links VALUES ('{direct}', '{}', 'purchase')", made[1])).await;
        assert!(twice.is_err());

        // Deleting and cancelling let go and book nothing; receipts stay with the booking.
        let (status, receipt) = bank.app.upload(ADMIN, &format!("/expenses/{}/receipts", made[0]), "bill.pdf").await;
        assert!(status.is_success(), "{receipt}");
        let (status, answer) = bank.app.call(ADMIN, Method::DELETE, &format!("/expenses/{}", made[0]), None).await;
        assert!(status.is_success(), "{answer}");
        let kept = get(&bank, &format!("/journal/{direct}/attachments")).await;
        assert_eq!(kept[0]["file_name"], "bill.pdf", "{kept}");
        let (status, _) = bank.app.call(ADMIN, Method::GET, &format!("/journal/attachments/{}/download", kept[0]["id"].as_str().unwrap()), None).await;
        assert!(status.is_success());
        post(&bank, &format!("/expenses/{}/cancel", made[1]), json!({})).await;
        assert_eq!(entries(&bank).await, before);
        assert_eq!(get(&bank, "/expenses/unrecorded").await["total"], 2);
    });
}

#[test]
fn an_open_record_is_paid_once() {
    run(|| async {
        let bank = Bank::open().await;
        let owed = booked(&bank, "2031-02-03", "Toner", "", &[("6500", "200", "0", false), ("2000", "0", "200", false)]).await;
        let second = booked(&bank, "2031-02-04", "Ink", "", &[("6500", "80", "0", false), ("2000", "0", "80", false)]).await;
        let made = record(&bank, json!([{ "entry_id": owed }, { "entry_id": second }])).await;

        // Paid in Konto: books the payment against payables, and stays then.
        let money = bank.ledger("1020").await;
        post(&bank, &format!("/expenses/{}/pay", made[0]), json!({ "payment_account_id": money, "payment_date": "2031-02-10" })).await;
        assert_eq!(bank.balance("2000").await.to_string(), "-80");
        refused(&bank, &format!("/expenses/{}/cancel", made[0]), json!({})).await;
        let (status, _) = bank.app.call(ADMIN, Method::DELETE, &format!("/expenses/{}", made[0]), None).await;
        assert!(status.is_client_error());

        // The accountant's payment arrives later: link it instead of booking again.
        let later = booked(&bank, "2031-02-12", "Paid ink", "", &[("2000", "80", "0", false), ("1020", "0", "80", false)]).await;
        let why = refused(&bank, &format!("/expenses/{}/pay", made[1]), json!({ "payment_account_id": money })).await;
        assert!(why.contains("paid_in_books"), "{why}");
        let before = entries(&bank).await;
        assert_eq!(get(&bank, &format!("/expenses/{}/book-payments", made[1])).await[0]["entry_id"], later.as_str());
        post(&bank, &format!("/expenses/{}/book-payment", made[1]), json!({ "entry_id": later })).await;
        assert_eq!(entries(&bank).await, before);
        assert_eq!(get(&bank, &format!("/expenses/{}", made[1])).await["status"], "paid");
    });
}

#[test]
fn assistants_preview_first() {
    run(|| async {
        let bank = Bank::open().await;
        let entry = booked(&bank, "2031-02-01", "Paper", "", &[("6500", "50", "0", false), ("1020", "0", "50", false)]).await;
        let list = bank.me.ok("list_unrecorded_bookings", json!({})).await;
        assert_eq!(list["total"], 1, "{list}");
        let items = json!([{ "entry_id": entry }]);
        let plan = bank.me.ok("preview_expense_records", json!({ "items": items })).await;
        bank.me.refused("create_expense_records", json!({ "items": items, "expected_total": "49" })).await;
        let made = bank.me.ok("create_expense_records", json!({ "items": items, "expected_total": plan["total"] })).await;
        assert_eq!(made["created"], 1, "{made}");
        let log = get(&bank, "/audit-log").await.to_string();
        assert!(log.contains(made["expense_ids"][0].as_str().unwrap()), "{log}");
    });
}
