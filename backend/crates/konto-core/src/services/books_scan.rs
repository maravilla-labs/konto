//! Which posted journal entries are purchases that no record stands for yet.

use chrono::NaiveDate;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::*;
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::{HashMap, HashSet};

pub(super) fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub(super) struct Entry {
    pub entry: journal_entry::Model,
    pub lines: Vec<journal_line::Model>,
}

pub(super) struct Books {
    pub accounts: HashMap<String, account::Model>,
    /// Posted entries that nothing stands for yet, oldest first.
    pub free: Vec<Entry>,
}

const PAYABLES: i32 = 2000;

impl Books {
    fn number(&self, line: &journal_line::Model) -> i32 {
        self.accounts.get(&line.account_id).map_or(0, |a| a.number)
    }

    /// An expense, or a purchase booked to stock or fixed assets.
    pub fn is_purchase(&self, line: &journal_line::Model) -> bool {
        self.accounts.get(&line.account_id).is_some_and(|a| {
            a.account_type == "expense"
                || (a.account_type == "asset" && matches!(a.number, 1200..=1299 | 1500..=1799))
        })
    }

    pub fn is_input_vat(&self, line: &journal_line::Model) -> bool {
        (1170..1180).contains(&self.number(line))
    }

    pub fn is_vat_owed(&self, line: &journal_line::Model) -> bool {
        (2200..2210).contains(&self.number(line))
    }

    pub fn is_payables(&self, line: &journal_line::Model) -> bool {
        self.number(line) == PAYABLES
    }

    /// Money or a debt to someone: what a purchase is paid with. Accruals,
    /// provisions and VAT are not.
    pub fn is_money(&self, line: &journal_line::Model) -> bool {
        self.accounts.get(&line.account_id).is_some_and(|a| match a.account_type.as_str() {
            "asset" => (1000..1100).contains(&a.number),
            "liability" | "equity" => !matches!(a.number, 2200..=2209 | 2300..=2399 | 2600..=2699),
            _ => false,
        })
    }

    pub async fn load(db: &impl ConnectionTrait) -> Result<Self, AppError> {
        let accounts: HashMap<_, _> =
            account::Entity::find().all(db).await.map_err(db_err)?.into_iter().map(|a| (a.id.clone(), a)).collect();
        let posted = journal_entry::Column::Status.eq(JournalStatus::Posted.as_str());
        let mut lines: HashMap<String, Vec<journal_line::Model>> = HashMap::new();
        let found = journal_line::Entity::find()
            .inner_join(journal_entry::Entity)
            .filter(posted.clone())
            .all(db)
            .await
            .map_err(db_err)?;
        for line in found {
            lines.entry(line.journal_entry_id.clone()).or_default().push(line);
        }
        let entries = journal_entry::Entity::find()
            .filter(posted)
            .order_by_asc(journal_entry::Column::Date)
            .order_by_asc(journal_entry::Column::CreatedAt)
            .all(db)
            .await
            .map_err(db_err)?;
        let (taken, references) = taken(db).await?;
        let mut books = Self { accounts, free: Vec::new() };
        let free = entries
            .into_iter()
            .map(|entry| Entry { lines: lines.remove(&entry.id).unwrap_or_default(), entry })
            .filter(|e| !taken.contains(&e.entry.id))
            .filter(|e| !e.entry.reference.as_ref().is_some_and(|r| references.contains(r)))
            // Opening and closing entries.
            .filter(|e| !e.entry.reference.as_ref().is_some_and(|r| r.starts_with("OPENING-") || r.starts_with("CLOSE-")))
            .filter(|e| !e.lines.iter().any(|l| books.number(l) >= 9000))
            .collect();
        books.free = without_reversed_by_hand(free);
        Ok(books)
    }
}

/// Entries a document stands for, and the references Konto gave the bookings of
/// its expenses (a correction replaces entries that nothing links to any more).
async fn taken(db: &impl ConnectionTrait) -> Result<(HashSet<String>, HashSet<String>), AppError> {
    let mut ids = HashSet::new();
    let mut references = HashSet::new();
    for e in expense::Entity::find().all(db).await.map_err(db_err)? {
        if let Some(number) = e.expense_number.filter(|_| !e.from_books) {
            references.extend([format!("PAY-{number}"), format!("COR-{number}"), number]);
        }
        ids.extend([e.journal_entry_id, e.payment_journal_entry_id].into_iter().flatten());
    }
    macro_rules! column {
        ($entity:ident, $column:ident) => {
            let found: Vec<Option<String>> = $entity::Entity::find()
                .select_only()
                .column($entity::Column::$column)
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            ids.extend(found.into_iter().flatten());
        };
    }
    column!(expense_book_link, JournalEntryId);
    column!(expense_correction, JournalEntryId);
    column!(invoice, JournalEntryId);
    column!(invoice, PaymentJournalEntryId);
    column!(invoice_payment, JournalEntryId);
    column!(credit_note, JournalEntryId);
    column!(payroll_run, JournalEntryId);
    column!(dunning_entry, JournalEntryId);
    column!(depreciation_entry, JournalEntryId);
    column!(currency_exchange, JournalEntryId);
    column!(vat_prior_correction, JournalEntryId);
    Ok((ids, references))
}

/// Leaves out an entry and a later one that books exactly the opposite, as when
/// a booking was taken back with an entry of its own.
fn without_reversed_by_hand(entries: Vec<Entry>) -> Vec<Entry> {
    type Sides = Vec<(String, Decimal, Decimal)>;
    let sides = |e: &Entry, swapped: bool| -> Sides {
        let mut s: Sides = e.lines.iter().map(|l| {
            let (d, c) = if swapped { (l.credit_amount, l.debit_amount) } else { (l.debit_amount, l.credit_amount) };
            (l.account_id.clone(), d, c)
        }).collect();
        s.sort();
        s
    };
    let mut waiting: HashMap<Sides, Vec<(usize, NaiveDate)>> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        waiting.entry(sides(e, false)).or_default().push((i, e.entry.date));
    }
    let mut gone = HashSet::new();
    for (i, e) in entries.iter().enumerate() {
        if gone.contains(&i) || !is_reversal(e) {
            continue;
        }
        let mirrored = waiting.get(&sides(e, true));
        // The nearest one before it.
        let original = mirrored.and_then(|m| {
            m.iter().rev().find(|(j, date)| *j != i && *date <= e.entry.date && !gone.contains(j))
        });
        if let Some((j, _)) = original {
            gone.extend([i, *j]);
        }
    }
    entries.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, e)| e).collect()
}

/// A booking that says it takes one back, or that brings money or a debt back.
fn is_reversal(e: &Entry) -> bool {
    let text = format!("{} {}", e.entry.description, e.entry.reference.as_deref().unwrap_or_default()).to_lowercase();
    ["storno", "reversal", "annulation", "extourne", "rev-", "stornierung", "annullamento"].iter().any(|w| text.contains(w))
}
