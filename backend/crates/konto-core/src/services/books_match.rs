//! Guesses from the text of a booking, which a person then confirms.

use konto_db::entities::{contact, journal_entry};
use rust_decimal::Decimal;

use super::books_proposals::{is_candidate, PaymentOption};
use super::books_scan::Books;

fn words(text: &str) -> String {
    let parts: Vec<String> = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    format!(" {} ", parts.join(" "))
}

/// The contact whose whole name stands in the text; the longest name wins.
pub(super) fn supplier<'a>(contacts: &'a [contact::Model], text: &str) -> Option<&'a contact::Model> {
    let text = words(text);
    contacts
        .iter()
        .filter(|c| c.name1.trim().chars().count() >= 3 && text.contains(&words(&c.name1)))
        .max_by_key(|c| (c.name1.len(), c.contact_type == "supplier"))
}

/// Unrecorded bookings that paid exactly this much of the supplier debt, from
/// the date of the purchase on; the likeliest first.
pub(super) fn payments(books: &Books, purchase: &journal_entry::Model, owed: Decimal, supplier: Option<&str>) -> Vec<PaymentOption> {
    let mut found: Vec<(bool, PaymentOption)> = books
        .free
        .iter()
        .filter(|e| e.entry.date >= purchase.date && e.entry.id != purchase.id && !is_candidate(books, e))
        .filter(|e| {
            let paid: Decimal = e.lines.iter().filter(|l| books.is_payables(l)).map(|l| l.debit_amount - l.credit_amount).sum();
            paid == owed
        })
        .map(|e| {
            let money = e.lines.iter().find(|l| books.is_money(l) && !books.is_payables(l) && !l.credit_amount.is_zero());
            let account = money.and_then(|l| books.accounts.get(&l.account_id));
            let text = words(&format!("{} {}", e.entry.description, e.entry.reference.as_deref().unwrap_or_default()));
            let named = supplier.is_some_and(|s| text.contains(&words(s)))
                || purchase.reference.as_deref().is_some_and(|r| text.contains(&words(r)));
            (named, PaymentOption {
                entry_id: e.entry.id.clone(),
                date: e.entry.date,
                reference: e.entry.reference.clone(),
                description: e.entry.description.clone(),
                account_id: account.map(|a| a.id.clone()),
                account_number: account.map(|a| a.number),
            })
        })
        .collect();
    found.sort_by_key(|(named, p)| (!named, p.date));
    found.into_iter().take(5).map(|(_, p)| p).collect()
}
