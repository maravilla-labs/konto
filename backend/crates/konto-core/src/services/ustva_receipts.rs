//! Which bookings count in a period, and how much of each.
//!
//! With VAT due when invoiced that is everything dated in the period. With VAT
//! due when paid (§ 20 UStG), the taxed lines of an invoice count with the share
//! of each payment in the period instead. Exempt and 0 % sales stay on their
//! booking date. A credit note counts only if its invoice had been paid by then.

use chrono::NaiveDate;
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
}

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn whole(entry: journal_entry::Model, untaxed_only: bool) -> Counted {
    Counted { shown: entry.clone(), entry, share: Decimal::ONE, taxed_sales_only: false, untaxed_only }
}

pub(super) async fn counted_entries(
    db: &DatabaseConnection,
    on_payment: bool,
    from: NaiveDate,
    to: NaiveDate,
    dated: Vec<journal_entry::Model>,
) -> Result<Vec<Counted>, AppError> {
    if !on_payment {
        return Ok(dated.into_iter().map(|e| whole(e, false)).collect());
    }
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

    // Booked sales whose taxed lines do not count on their own date.
    let mut waiting: HashSet<&str> = HashSet::new();
    let mut result = Vec::new();
    for inv in &invoices {
        let Some(sale) = inv.journal_entry_id.as_ref().and_then(|id| entries.get(id)) else { continue };
        waiting.insert(sale.id.as_str());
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
                if at.date >= from && at.date <= to {
                    result.push(Counted {
                        entry: sale.clone(),
                        shown: at.clone(),
                        share,
                        taxed_sales_only: true,
                        untaxed_only: false,
                    });
                }
            }
        }
    }
    for note in &notes {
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
    result.extend(dated.into_iter().map(|e| {
        let untaxed_only = waiting.contains(e.id.as_str());
        whole(e, untaxed_only)
    }));
    Ok(result)
}
