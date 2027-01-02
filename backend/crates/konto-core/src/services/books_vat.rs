//! Some books carry the VAT of a purchase as an entry of its own (input VAT
//! against the same bank or supplier account). It belongs to the purchase.

use rust_decimal::Decimal;
use std::collections::HashMap;

use super::books_scan::{Books, Entry};

/// Purchase (index into `books.free`) to the VAT entries that belong to it.
pub(super) fn companions(books: &Books, purchases: &[(usize, &Entry)]) -> HashMap<usize, Vec<usize>> {
    let mut found: HashMap<usize, Vec<usize>> = HashMap::new();
    let credit = |e: &Entry| e.lines.iter().find(|l| l.credit_amount > Decimal::ZERO).map(|l| l.account_id.clone());
    for (j, tax) in books.free.iter().enumerate() {
        let only_tax = tax.lines.iter().any(|l| books.is_input_vat(l) && l.debit_amount > Decimal::ZERO)
            && tax.lines.iter().all(|l| books.is_input_vat(l) || (books.is_money(l) && l.debit_amount.is_zero()));
        if !only_tax {
            continue;
        }
        let same: Vec<&(usize, &Entry)> = purchases
            .iter()
            .filter(|(_, p)| p.entry.date == tax.entry.date && credit(p) == credit(tax))
            .filter(|(_, p)| match &tax.entry.reference {
                Some(r) => p.entry.reference.as_ref() == Some(r),
                None => p.entry.reference.is_none() && p.entry.description == tax.entry.description,
            })
            // The purchase carries the VAT code and no VAT line of its own.
            .filter(|(_, p)| p.lines.iter().any(|l| l.vat_rate_id.is_some()) && !p.lines.iter().any(|l| books.is_input_vat(l)))
            .collect();
        // Of several rows under one number, each gets one VAT entry, the same text first.
        let free = |i: &usize| !found.contains_key(i);
        let chosen = same.iter().find(|(i, p)| free(i) && p.entry.description == tax.entry.description)
            .or_else(|| same.iter().find(|(i, _)| free(i)));
        if let Some((i, _)) = chosen {
            found.entry(*i).or_default().push(j);
        }
    }
    found
}
