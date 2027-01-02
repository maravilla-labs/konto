//! Everything a bank transaction could belong to, loaded once for many of them.
use std::collections::{HashMap, HashSet};

use chrono::{Days, NaiveDate};
use konto_common::enums::{ExpenseStatus, InvoiceStatus, JournalStatus, PayrollRunStatus};
use konto_common::error::AppError;
use konto_db::entities::*;
use konto_db::repository::bank_match_repo::BankMatchRepo;
use konto_db::repository::invoice_repo::InvoiceRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::expense_difference;
use super::invoice_balance;
use super::bank_match_targets::moved;
use super::bank_reconciliation_service::db_err;
use super::exchange_rate_service::ExchangeRateService;
use super::expense_payee::{find_payee, iban_to_pay};
use super::iban::normalize_iban;
use super::qr_bill::{generate_creditor_reference, generate_qrr_reference};

/// Days between a booking in the journal and the line on the statement.
pub(super) const NEAR: u64 = 14;

pub(super) struct Item {
    pub kind: &'static str,
    pub id: String,
    /// Number and name, to show.
    pub label: String,
    pub number: Option<String>,
    pub name: String,
    pub iban: Option<String>,
    /// Payment references that belong to nothing else.
    pub references: Vec<String>,
    /// Positive, in its own currency.
    pub open: Decimal,
    pub currency_id: String,
    pub date: NaiveDate,
}

pub(super) struct OpenItems {
    pub incoming: Vec<Item>,
    pub outgoing: Vec<Item>,
    /// Posted entries without a bank transaction, with their signed amount.
    pub entries: Vec<(Item, Decimal)>,
    /// Accounts used before, by IBAN or name of the other side.
    pub accounts: HashMap<String, HashMap<String, usize>>,
    pub account_names: HashMap<String, String>,
    pub currency_id: String,
}

/// Letters and digits only, to compare what people and banks write differently.
pub(super) fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect()
}

/// Interest from a bank is something else than fees to it, so the direction counts.
fn other_sides(tx: &bank_transaction::Model) -> impl Iterator<Item = String> + '_ {
    let sign = if tx.amount > Decimal::ZERO { '+' } else { '-' };
    let names = [&tx.counterparty_iban, &tx.counterparty_name].into_iter().flatten().map(|t| plain(t));
    names.filter(|t| !t.is_empty()).map(move |t| format!("{sign}{t}"))
}

impl OpenItems {
    /// `days` are the first and last day of the transactions to match.
    pub async fn load(
        db: &DatabaseConnection,
        bank: &bank_account::Model,
        days: (NaiveDate, NaiveDate),
    ) -> Result<Self, AppError> {
        let base = ExchangeRateService::base_currency(db).await?.id;
        let mut outgoing = expenses(db).await?;
        outgoing.extend(payouts(db, &base).await?);
        let entries = match &bank.account_id {
            Some(ledger) => entries(db, ledger, &base, days).await?,
            None => vec![],
        };
        let (accounts, account_names) = accounts_used(db).await?;
        Ok(Self {
            incoming: invoices(db, &base).await?,
            outgoing,
            entries,
            accounts,
            account_names,
            currency_id: bank.currency_id.clone().unwrap_or(base),
        })
    }

    /// What can be paid in or out of a bank, to choose from.
    pub async fn payable(db: &DatabaseConnection) -> Result<Vec<Item>, AppError> {
        let base = ExchangeRateService::base_currency(db).await?.id;
        Ok([invoices(db, &base).await?, expenses(db).await?, payouts(db, &base).await?].into_iter().flatten().collect())
    }

    /// Accounts that were chosen for the same payer or payee, the usual one first.
    pub fn accounts_for(&self, tx: &bank_transaction::Model) -> Vec<(String, usize)> {
        let mut found: Vec<_> = other_sides(tx).find_map(|side| self.accounts.get(&side)).into_iter().flatten()
            .map(|(id, times)| (id.clone(), *times)).collect();
        found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        found
    }
}

async fn invoices(db: &DatabaseConnection, base: &str) -> Result<Vec<Item>, AppError> {
    // Settled invoices stay while a reminder fee of theirs is open.
    let statuses = [InvoiceStatus::Sent, InvoiceStatus::Overdue, InvoiceStatus::Partial, InvoiceStatus::Paid, InvoiceStatus::Credited]
        .map(|s| s.to_string());
    let all = InvoiceRepo::find_by_status_list(db, &statuses.each_ref().map(String::as_str)).await.map_err(db_err)?;
    let contacts: HashMap<_, _> = contact::Entity::find().all(db).await.map_err(db_err)?.into_iter().map(|c| (c.id.clone(), c)).collect();
    let mut items = Vec::new();
    for inv in all {
        let state = invoice_balance::balance(db, &inv).await?;
        let settled = state.open.is_zero();
        let open = if settled { state.fee_open } else { state.open };
        if open <= Decimal::ZERO {
            continue;
        }
        let contact = contacts.get(&inv.contact_id);
        let name = contact.map(|c| format!("{} {}", c.name1, c.name2.clone().unwrap_or_default()).trim().to_string()).unwrap_or_default();
        let number = inv.invoice_number.clone();
        let references = number.iter().flat_map(|n| [generate_creditor_reference(n), generate_qrr_reference(n)]).map(|r| plain(&r)).collect();
        items.push(Item {
            kind: "invoice",
            label: format!("{} {name}", number.clone().unwrap_or_default()).trim().to_string(),
            id: inv.id,
            number,
            name,
            iban: contact.and_then(|c| c.iban.as_deref()).map(normalize_iban),
            references,
            open,
            currency_id: inv.currency_id.unwrap_or_else(|| base.to_string()),
            date: inv.issue_date,
        });
    }
    Ok(items)
}

/// Approved expenses, and differences still to pay. What a supplier owes us is
/// chosen by hand: it is money coming in.
async fn expenses(db: &DatabaseConnection) -> Result<Vec<Item>, AppError> {
    let all = expense::Entity::find().filter(expense::Column::Status.eq(ExpenseStatus::Approved.as_str()))
        .order_by_asc(expense::Column::ExpenseDate).all(db).await.map_err(db_err)?;
    let mut all: Vec<(expense::Model, Decimal)> = all.into_iter().map(|e| (e.clone(), e.total)).collect();
    let differences = expense_difference::all_open(db).await?;
    all.extend(differences.into_iter().filter(|d| d.1 > Decimal::ZERO).map(|d| (d.0, d.1)));
    let mut items = Vec::new();
    for (exp, open) in all {
        let payee = find_payee(db, &exp).await?;
        let name = payee.as_ref().map(|p| p.party.name.clone()).unwrap_or_default();
        items.push(Item {
            kind: "expense",
            label: format!("{} {name} {}", exp.expense_number.as_deref().unwrap_or_default(), exp.description)
                .split_whitespace().collect::<Vec<_>>().join(" "),
            iban: iban_to_pay(&exp, payee.as_ref()),
            references: exp.payment_reference.iter().map(|r| plain(r)).filter(|r| !r.is_empty()).collect(),
            number: exp.expense_number,
            id: exp.id,
            name,
            open,
            currency_id: exp.currency_id,
            date: exp.expense_date,
        });
    }
    Ok(items)
}

/// Salaries of approved runs without a bank transaction, and each run as a whole.
async fn payouts(db: &DatabaseConnection, base: &str) -> Result<Vec<Item>, AppError> {
    let statuses = [PayrollRunStatus::Approved, PayrollRunStatus::Paid].map(|s| s.to_string());
    let runs = payroll_run::Entity::find().filter(payroll_run::Column::Status.is_in(statuses)).all(db).await.map_err(db_err)?;
    let matched: HashSet<_> = BankMatchRepo::find_by_kind(db, "payout").await.map_err(db_err)?.into_iter().filter_map(|m| m.target_id).collect();
    let all = payout_entry::Entity::find().all(db).await.map_err(db_err)?;
    let mut items = Vec::new();
    for run in runs {
        let open: Vec<_> = all.iter().filter(|p| p.payroll_run_id == run.id && p.amount > Decimal::ZERO && !matched.contains(&p.id)).collect();
        let month = format!("{:02}/{}", run.period_month, run.period_year);
        let item = |kind, id: &str, label, name: &str, iban, references, open| Item {
            kind, id: id.into(), label, number: None, name: name.into(), iban, references, open,
            currency_id: base.into(), date: run.run_date,
        };
        for p in &open {
            let label = format!("{month} {}", p.recipient_name);
            items.push(item("payout", &p.id, label, &p.recipient_name, Some(normalize_iban(&p.iban)), vec![plain(&p.payment_reference)], p.amount));
        }
        if open.len() > 1 {
            items.push(item("payroll_run", &run.id, format!("{month} ({})", open.len()), "", None, vec![], open.iter().map(|p| p.amount).sum()));
        }
    }
    Ok(items)
}

async fn entries(
    db: &DatabaseConnection,
    ledger: &str,
    base: &str,
    days: (NaiveDate, NaiveDate),
) -> Result<Vec<(Item, Decimal)>, AppError> {
    use journal_entry::Column as Entry;
    let from = days.0.checked_sub_days(Days::new(NEAR)).unwrap_or(days.0);
    let to = days.1.checked_add_days(Days::new(NEAR)).unwrap_or(days.1);
    let on_bank = journal_line::Entity::find().select_only().column(journal_line::Column::JournalEntryId)
        .filter(journal_line::Column::AccountId.eq(ledger)).into_query();
    let found = journal_entry::Entity::find()
        .filter(Entry::Status.eq(JournalStatus::Posted.as_str()))
        .filter(Entry::Date.between(from, to))
        .filter(Entry::Id.in_subquery(on_bank))
        .all(db).await.map_err(db_err)?;
    let mut used = entries_in_use(db).await?;
    used.extend(super::year_openings::find(db).await?.left_out());
    // Reversed by a counter-entry, and the counter-entry itself.
    for note in vat_prior_correction::Entity::find().all(db).await.map_err(db_err)? {
        if let Some(first) = note.reverses {
            used.extend([first, note.journal_entry_id]);
        }
    }
    let mut lines: HashMap<String, Vec<journal_line::Model>> = HashMap::new();
    for line in journal_line::Entity::find().filter(journal_line::Column::AccountId.eq(ledger)).all(db).await.map_err(db_err)? {
        lines.entry(line.journal_entry_id.clone()).or_default().push(line);
    }
    Ok(found.into_iter().filter(|e| !used.contains(&e.id)).filter_map(|e| {
        let amount = moved(lines.get(&e.id)?, ledger);
        let label = format!("{} {}", e.reference.unwrap_or_default(), e.description).trim().to_string();
        Some((Item {
            kind: "entry", id: e.id, label, number: None, name: String::new(), iban: None, references: vec![],
            open: amount.abs(), currency_id: base.into(), date: e.date,
        }, amount))
    }).collect())
}

/// Journal entries behind which a bank transaction already stands.
async fn entries_in_use(db: &DatabaseConnection) -> Result<HashSet<String>, AppError> {
    let mut used: HashSet<String> = bank_match::Entity::find().filter(bank_match::Column::UndoneAt.is_null())
        .all(db).await.map_err(db_err)?.into_iter().filter_map(|m| m.journal_entry_id).collect();
    let matched = bank_transaction::Entity::find().filter(bank_transaction::Column::Status.eq("matched")).all(db).await.map_err(db_err)?;
    let (mut invoices, mut expenses) = (HashSet::new(), HashSet::new());
    for tx in matched {
        used.extend(tx.matched_journal_entry_id);
        invoices.extend(tx.matched_invoice_id);
        expenses.extend(tx.matched_expense_id);
    }
    let paid = invoice::Entity::find().filter(invoice::Column::PaymentJournalEntryId.is_not_null()).all(db).await.map_err(db_err)?;
    used.extend(paid.into_iter().filter(|i| invoices.contains(&i.id)).filter_map(|i| i.payment_journal_entry_id));
    let paid = expense::Entity::find().filter(expense::Column::PaymentJournalEntryId.is_not_null()).all(db).await.map_err(db_err)?;
    used.extend(paid.into_iter().filter(|e| expenses.contains(&e.id)).filter_map(|e| e.payment_journal_entry_id));
    Ok(used)
}

type Used = HashMap<String, HashMap<String, usize>>;

async fn accounts_used(db: &DatabaseConnection) -> Result<(Used, HashMap<String, String>), AppError> {
    let booked = BankMatchRepo::find_by_kind(db, "account").await.map_err(db_err)?;
    let transactions: HashMap<_, _> = bank_transaction::Entity::find().filter(bank_transaction::Column::Status.eq("matched"))
        .all(db).await.map_err(db_err)?.into_iter().map(|t| (t.id.clone(), t)).collect();
    let mut used = Used::new();
    for found in booked {
        let (Some(tx), Some(account)) = (transactions.get(&found.bank_transaction_id), found.target_id) else { continue };
        for side in other_sides(tx) {
            *used.entry(side).or_default().entry(account.clone()).or_default() += 1;
        }
    }
    let names = account::Entity::find().filter(account::Column::IsActive.eq(true)).all(db).await.map_err(db_err)?;
    Ok((used, names.into_iter().map(|a| (a.id, format!("{} {}", a.number, a.name))).collect()))
}
