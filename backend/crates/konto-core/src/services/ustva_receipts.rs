//! Which bookings count in a period, and how much of each.
//!
//! Bookings count by their date, except the sales of invoices: tax arises with
//! the period in which the work or delivery took place (§ 13 (1) Nr. 1 a UStG),
//! and the form asks for exempt sales in that period too. An invoice written
//! before then counts on its own date, which is never late. Supplies of goods
//! into the EU count with the invoice, at the latest in the month after the
//! delivery (§ 18b UStG, instructions to line 19 of the form).
//!
//! With VAT due when paid (§ 20 UStG), the taxed lines of an invoice count with
//! the share of each payment in the period instead. A credit note counts only if
//! its invoice had been paid by then.

use chrono::{Datelike, Days, Months, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{credit_note, invoice, invoice_payment, journal_entry};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::{HashMap, HashSet};

pub(super) struct Counted {
    /// Whose lines are read
    pub entry: journal_entry::Model,
    /// What the figure shows as its origin: the entry itself or the payment
    pub shown: journal_entry::Model,
    /// Part of the taxed sales that counts
    pub share: Decimal,
    /// A payment: only the taxed sales of the invoice
    pub taxed_sales_only: bool,
    /// An invoice whose taxed sales wait for the money
    pub untaxed_only: bool,
    /// Goods into the EU count in another period
    pub skip_eu: bool,
    /// Everything but goods into the EU counts in another period
    pub skip_other: bool,
}

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn whole(entry: journal_entry::Model, untaxed_only: bool) -> Counted {
    Counted {
        shown: entry.clone(),
        entry,
        share: Decimal::ONE,
        taxed_sales_only: false,
        untaxed_only,
        skip_eu: false,
        skip_other: false,
    }
}

pub(super) async fn counted_entries(
    db: &DatabaseConnection,
    on_payment: bool,
    from: NaiveDate,
    to: NaiveDate,
    dated: Vec<journal_entry::Model>,
) -> Result<Vec<Counted>, AppError> {
    let invoices = invoice::Entity::find().all(db).await.map_err(database)?;
    let payments = invoice_payment::Entity::find().all(db).await.map_err(database)?;
    let notes = credit_note::Entity::find().all(db).await.map_err(database)?;
    let entries: HashMap<String, journal_entry::Model> = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq("posted"))
        .all(db)
        .await
        .map_err(database)?
        .into_iter()
        .map(|e| (e.id.clone(), e))
        .collect();
    let reversals: HashMap<&str, &journal_entry::Model> =
        entries.values().filter_map(|e| Some((e.reverses_id.as_deref()?, e))).collect();

    // Payments of each invoice: date, amount, entry.
    let mut paid: HashMap<&str, Vec<(Decimal, &journal_entry::Model)>> = HashMap::new();
    for p in &payments {
        if let Some(entry) = p.journal_entry_id.as_ref().and_then(|id| entries.get(id)) {
            paid.entry(p.invoice_id.as_str()).or_default().push((p.amount, entry));
        }
    }
    for inv in &invoices {
        if let Some(entry) = inv.payment_journal_entry_id.as_ref().and_then(|id| entries.get(id)) {
            let list = paid.entry(inv.id.as_str()).or_default();
            if !list.iter().any(|(_, e)| e.id == entry.id) {
                let rest = inv.total - list.iter().map(|(a, _)| *a).sum::<Decimal>();
                list.push((rest, entry));
            }
        }
    }

    // Booked sales count by when they were performed, not by their entry alone.
    let mut sales: HashSet<&str> = HashSet::new();
    // Entries whose taxed lines wait for the money.
    let mut waiting: HashSet<&str> = HashSet::new();
    let mut result = Vec::new();
    let within = |date: NaiveDate| date >= from && date <= to;
    for inv in &invoices {
        let Some(sale) = inv.journal_entry_id.as_ref().and_then(|id| entries.get(id)) else { continue };
        sales.insert(sale.id.as_str());
        let performed = inv.service_date_end.or(inv.service_date).unwrap_or(inv.issue_date);
        let (other, eu) = (within(sale.date.min(performed)), within(sale.date.min(month_after(performed))));
        if other || eu {
            result.push(Counted { skip_eu: !eu, skip_other: !other, ..whole(sale.clone(), on_payment) });
        }
        if !on_payment {
            continue;
        }
        if let Some(reversal) = reversals.get(sale.id.as_str()) {
            waiting.insert(reversal.id.as_str());
        }
        for (amount, payment) in paid.get(inv.id.as_str()).into_iter().flatten() {
            if inv.total.is_zero() {
                continue;
            }
            let share = *amount / inv.total;
            let undone = reversals.get(payment.id.as_str()).map(|r| (-share, *r));
            for (share, at) in [Some((share, *payment)), undone].into_iter().flatten() {
                if within(at.date) {
                    let received = Counted { shown: at.clone(), share, taxed_sales_only: true, ..whole(sale.clone(), false) };
                    result.push(received);
                }
            }
        }
    }
    for note in notes.iter().filter(|_| on_payment) {
        let Some(entry) = note.journal_entry_id.as_ref().and_then(|id| entries.get(id)) else { continue };
        let Some(invoice) = note.invoice_id.as_deref() else { continue };
        let total = invoices.iter().find(|i| i.id == invoice).map(|i| i.total);
        let received: Decimal = paid
            .get(invoice)
            .into_iter()
            .flatten()
            .filter(|(_, e)| e.date <= entry.date)
            .map(|(a, _)| *a)
            .sum();
        if total.is_some_and(|t| received < t) {
            waiting.insert(entry.id.as_str());
        }
    }
    result.extend(dated.into_iter().filter(|e| !sales.contains(e.id.as_str())).map(|e| {
        let untaxed_only = waiting.contains(e.id.as_str());
        whole(e, untaxed_only)
    }));
    Ok(result)
}

/// The last day of the month after the one of `date`.
fn month_after(date: NaiveDate) -> NaiveDate {
    date.with_day(1)
        .and_then(|first| first.checked_add_months(Months::new(2)))
        .and_then(|third| third.checked_sub_days(Days::new(1)))
        .unwrap_or(date)
}
