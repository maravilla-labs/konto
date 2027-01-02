//! Why the open receivables and payables lists differ from the ledger accounts.

use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_db::entities::{account, credit_note, expense, expense_book_link, expense_correction, invoice, invoice_payment, journal_entry};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

use super::account_role::AccountRole;
use super::{ledger_lines, open_sums};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// How many bookings or documents are named per cause.
const NAMED: usize = 25;

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    /// entry, invoice or expense
    pub kind: &'static str,
    pub id: String,
    pub date: NaiveDate,
    pub label: String,
    /// What it adds to the difference (ledger minus list).
    pub amount: Decimal,
}

#[derive(Debug, Default, Serialize)]
pub struct Cause {
    pub total: Decimal,
    pub count: usize,
    /// The largest ones.
    pub items: Vec<Item>,
}

#[derive(Debug, Serialize)]
pub struct Reconciliation {
    pub account_id: String,
    pub account_number: i32,
    pub account_name: String,
    /// Owed to the company for receivables, by the company for payables.
    pub ledger: Decimal,
    pub list: Decimal,
    pub difference: Decimal,
    /// Bookings on the account that belong to no invoice or expense.
    pub without_document: Cause,
    /// Open documents with no booking on the account, such as open items taken over.
    pub not_booked: Cause,
    /// Documents whose bookings leave another amount on the account than is open.
    pub booked_differently: Cause,
}

/// Which document each entry belongs to.
async fn owners(db: &DatabaseConnection, receivable: bool) -> Result<HashMap<String, String>, AppError> {
    let mut of = HashMap::new();
    if receivable {
        for i in invoice::Entity::find().all(db).await.map_err(db_err)? {
            for entry in [i.journal_entry_id, i.payment_journal_entry_id].into_iter().flatten() {
                of.insert(entry, i.id.clone());
            }
        }
        for p in invoice_payment::Entity::find().all(db).await.map_err(db_err)? {
            of.extend(p.journal_entry_id.map(|e| (e, p.invoice_id)));
        }
        for c in credit_note::Entity::find().all(db).await.map_err(db_err)? {
            if let (Some(entry), Some(invoice)) = (c.journal_entry_id, c.invoice_id) {
                of.insert(entry, invoice);
            }
        }
    } else {
        for e in expense::Entity::find().all(db).await.map_err(db_err)? {
            for entry in [e.journal_entry_id, e.payment_journal_entry_id].into_iter().flatten() {
                of.insert(entry, e.id.clone());
            }
        }
        for l in expense_book_link::Entity::find().all(db).await.map_err(db_err)? {
            of.insert(l.journal_entry_id, l.expense_id);
        }
        for c in expense_correction::Entity::find().all(db).await.map_err(db_err)? {
            of.extend(c.journal_entry_id.map(|e| (e, c.expense_id)));
        }
    }
    Ok(of)
}

fn cause(mut items: Vec<Item>) -> Cause {
    items.retain(|i| !i.amount.is_zero());
    items.sort_by(|a, b| b.amount.abs().cmp(&a.amount.abs()).then(a.date.cmp(&b.date)));
    let total = items.iter().map(|i| i.amount).sum();
    let count = items.len();
    items.truncate(NAMED);
    Cause { total, count, items }
}

/// `None` where no receivables or payables account is chosen.
pub async fn reconcile(db: &DatabaseConnection, receivable: bool) -> Result<Option<Reconciliation>, AppError> {
    let role = if receivable { AccountRole::Receivables } else { AccountRole::Payables };
    let Some(account): Option<account::Model> = role.find(db).await? else { return Ok(None) };

    // Per document: what its bookings leave on the account, and what is open.
    let mut listed: BTreeMap<String, Item> = BTreeMap::new();
    if receivable {
        for (i, open) in open_sums::invoices(db).await? {
            let label = i.invoice_number.clone().unwrap_or_else(|| i.id.clone());
            listed.insert(i.id.clone(), Item { kind: "invoice", id: i.id, date: i.issue_date, label, amount: open });
        }
    } else {
        for (e, open) in open_sums::expenses(db).await? {
            let label = format!("{} {}", e.expense_number.clone().unwrap_or_default(), e.description).trim().to_string();
            let item = Item { kind: "expense", id: e.id.clone(), date: e.expense_date, label, amount: Decimal::ZERO };
            listed.entry(e.id).or_insert(item).amount += open;
        }
    }

    let owner = owners(db, receivable).await?;
    let sign = if receivable { Decimal::ONE } else { -Decimal::ONE };
    let mut booked: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut loose: BTreeMap<String, Item> = BTreeMap::new();
    let mut reverses: HashMap<String, String> = HashMap::new();
    let lines = ledger_lines::counted(db, None, None).await?;
    for (_, entry) in &lines {
        reverses.extend(entry.reverses_id.clone().map(|of| (entry.id.clone(), of)));
    }
    let mut ledger = Decimal::ZERO;
    for (line, entry) in lines.into_iter().filter(|(l, _)| l.account_id == account.id) {
        let amount = sign * (line.debit_amount - line.credit_amount);
        ledger += amount;
        let first = reverses.get(&entry.id).unwrap_or(&entry.id);
        match owner.get(&entry.id).or_else(|| owner.get(first)) {
            Some(document) => *booked.entry(document.clone()).or_default() += amount,
            None => loose.entry(first.clone()).or_insert_with(|| item_of(&entry)).amount += amount,
        }
    }

    let list: Decimal = listed.values().map(|i| i.amount).sum();
    let mut not_booked = Vec::new();
    let mut differently = Vec::new();
    for (id, item) in &listed {
        match booked.get(id) {
            // A foreign open item is booked against itself: nothing on the account.
            Some(amount) if !amount.is_zero() => {
                differently.push(Item { amount: *amount - item.amount, ..item.clone() })
            }
            _ => not_booked.push(Item { amount: -item.amount, ..item.clone() }),
        }
    }
    // Documents that are no longer open but left something on the account.
    for (id, amount) in booked.iter().filter(|(id, a)| !listed.contains_key(*id) && !a.is_zero()) {
        differently.extend(document(db, receivable, id, *amount).await?);
    }

    Ok(Some(Reconciliation {
        account_id: account.id,
        account_number: account.number,
        account_name: account.name,
        ledger,
        list,
        difference: ledger - list,
        without_document: cause(loose.into_values().collect()),
        not_booked: cause(not_booked),
        booked_differently: cause(differently),
    }))
}

fn item_of(entry: &journal_entry::Model) -> Item {
    let label = format!("{} {}", entry.reference.clone().unwrap_or_default(), entry.description).trim().to_string();
    Item { kind: "entry", id: entry.id.clone(), date: entry.date, label, amount: Decimal::ZERO }
}

async fn document(
    db: &DatabaseConnection,
    receivable: bool,
    id: &str,
    amount: Decimal,
) -> Result<Option<Item>, AppError> {
    Ok(if receivable {
        invoice::Entity::find_by_id(id).one(db).await.map_err(db_err)?.map(|i| Item {
            kind: "invoice",
            label: i.invoice_number.unwrap_or_else(|| i.id.clone()),
            id: i.id,
            date: i.issue_date,
            amount,
        })
    } else {
        expense::Entity::find_by_id(id).one(db).await.map_err(db_err)?.map(|e| Item {
            kind: "expense",
            label: format!("{} {}", e.expense_number.unwrap_or_default(), e.description).trim().to_string(),
            id: e.id,
            date: e.expense_date,
            amount,
        })
    })
}
