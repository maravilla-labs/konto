//! An entry is taken back once, and what is taken back is acted on no more.

use konto_core::services::journal_service::JournalService;
use axum::http::Method;
use chrono::{Datelike, Local};
use serde_json::json;

use crate::bank::{id, Bank};
use crate::camt::line;
use crate::correction::{books, expense, input_vat, post, refused};
use crate::harness::*;

/// An approved expense of last year, whose return is then handed in.
async fn declared() -> (Bank, String, String) {
    let (bank, _) = books().await;
    let year = Local::now().year() - 1;
    let made = expense(&bank, "108.10", &format!("{year}-02-01")).await;
    let quarter = json!({ "from_date": format!("{year}-01-01"), "to_date": format!("{year}-03-31"),
        "filed_on": format!("{year}-04-10") });
    post(&bank, "/vat-returns", quarter).await;
    let found = bank.app.call(ADMIN, Method::GET, &format!("/expenses/{made}"), None).await.1;
    let entry = found["journal_entry_id"].as_str().unwrap().to_string();
    (bank, made, entry)
}

#[test]
fn two_at_once_book_one_counter_entry() {
    run(|| async {
        let (bank, made, entry) = declared().await;
        let cancel = format!("/expenses/{made}/cancel");
        let by_hand = format!("/journal/{entry}/reverse");
        let send = |path| bank.app.call(ADMIN, Method::POST, path, Some(json!({})));
        let (a, b, c, d) = tokio::join!(send(&cancel), send(&cancel), send(&by_hand), send(&by_hand));
        let worked = [a.0, b.0, c.0, d.0].iter().filter(|s| s.is_success()).count();
        // The expense once, or the entry once: never a second counter-entry.
        assert_eq!(worked, 1, "{a:?} {b:?} {c:?} {d:?}");
        assert_eq!((bank.balance("1170").await, bank.balance("2000").await), (0.into(), 0.into()));
        input_vat(&bank).await;
    });
}

#[test]
fn what_was_reversed_by_hand_is_acted_on_no_more() {
    run(|| async {
        let (bank, made, entry) = declared().await;
        // The journal refuses this now; an earlier version let it through.
        let why = refused(&bank, &format!("/journal/{entry}/reverse"), json!({})).await;
        assert!(why.contains("entry_of_expense"), "{why}");
        JournalService::reverse_entry(&bank.app.state.db, &entry, "u").await.unwrap();

        let why = refused(&bank, &format!("/journal/{entry}/reverse"), json!({})).await;
        assert!(why.contains("reversed already"), "{why}");
        let path = format!("/expenses/{made}/correction");
        for path in [format!("{path}/preview"), path.clone()] {
            let why = refused(&bank, &path, json!({ "amount": "216.20" })).await;
            assert!(why.contains("reversed"), "{why}");
        }
        let money = bank.ledger("1020").await;
        let today = Local::now().date_naive().to_string();
        let why = refused(&bank, &format!("/expenses/{made}/pay"),
            json!({ "payment_account_id": money, "payment_date": today })).await;
        assert!(why.contains("reversed"), "{why}");

        // Neither the entry taken back nor its counter-entry is matched.
        bank.import(&[line(&today, "-108.10", "Example GmbH", "", "")]).await;
        let found = bank.suggested("-108.10").await;
        assert!(found.iter().all(|s| s["target_type"] != "entry"), "{found:?}");
        let why = bank.reconcile("-108.10", json!({ "target_type": "entry", "target_id": entry })).await;
        assert!(why.as_deref().is_some_and(|w| w.contains("posted")), "{why:?}");
        let all = bank.app.call(ADMIN, Method::GET, "/journal?per_page=50", None).await.1;
        let counter = all["data"].as_array().unwrap().iter()
            .find(|e| e["description"].as_str().unwrap_or_default().starts_with("Reversal of")).map(id).unwrap();
        let why = refused(&bank, &format!("/journal/{counter}/reverse"), json!({})).await;
        assert!(why.contains("reversed already"), "{why}");
    });
}

#[test]
fn an_entry_replaced_by_a_correction_is_not_reversed_again() {
    run(|| async {
        let (bank, made, entry) = declared().await;
        post(&bank, &format!("/expenses/{made}/correction"), json!({ "amount": "216.20" })).await;
        let why = refused(&bank, &format!("/journal/{entry}/reverse"), json!({})).await;
        assert!(why.contains("reversed already"), "{why}");
        assert_eq!(bank.balance("2000").await, "-216.20".parse().unwrap());
    });
}
