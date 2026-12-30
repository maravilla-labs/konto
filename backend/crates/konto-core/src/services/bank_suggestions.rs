//! What a bank transaction probably belongs to, and why. Only what cannot be
//! mistaken is matched without asking.
use konto_common::error::AppError;
use konto_db::entities::{bank_account, bank_transaction};
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::bank_transaction_repo::BankTransactionRepo;
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;

use super::bank_open_items::{plain, Item, OpenItems, NEAR};
use super::bank_reconciliation_service::{db_err, BankReconciliationService};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Reference,
    Number,
    Amount,
    Name,
    Iban,
    AlreadyBooked,
    UsedBefore,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Number => "number",
            Self::Amount => "amount",
            Self::Name => "name",
            Self::Iban => "iban",
            Self::AlreadyBooked => "already_booked",
            Self::UsedBefore => "used_before",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Suggestion {
    /// invoice, expense, payout, payroll_run, entry or account
    pub target_type: &'static str,
    pub target_id: String,
    pub label: String,
    /// What is open, in its own currency; nothing for an account.
    pub open_amount: Option<Decimal>,
    pub currency_id: Option<String>,
    pub date: Option<chrono::NaiveDate>,
    pub reasons: Vec<Reason>,
    /// Safe to match without asking.
    pub certain: bool,
}

pub struct AutoMatched {
    pub matched: Vec<(bank_transaction::Model, Suggestion)>,
    /// Transactions left, with what they could be.
    pub open: Vec<(bank_transaction::Model, Vec<Suggestion>)>,
}

/// Enough to choose from.
const MOST: usize = 8;

/// Whether a text names a number, however it is separated: "RE 2031 001".
fn names_number(text: &str, number: &str) -> bool {
    let number = plain(number);
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(plain).collect();
    !number.is_empty() && (0..words.len()).any(|i| (i + 1..=words.len().min(i + 5)).any(|to| words[i..to].concat() == number))
}

/// Short numbers without letters can be anything, a date or an amount too.
fn distinct(number: &str) -> bool {
    let number = plain(number);
    number.len() >= 7 || (number.len() >= 5 && number.chars().any(char::is_alphabetic))
}

fn reasons(tx: &bank_transaction::Model, item: &Item, same_currency: bool) -> Vec<Reason> {
    let mut found = Vec::new();
    let given: Vec<String> = [&tx.reference, &tx.end_to_end_id].into_iter().flatten().map(|r| plain(r)).collect();
    if item.references.iter().any(|r| given.contains(r)) {
        found.push(Reason::Reference);
    }
    let texts = [Some(&tx.description), tx.reference.as_ref(), tx.end_to_end_id.as_ref()];
    if item.number.as_ref().is_some_and(|n| texts.into_iter().flatten().any(|t| names_number(t, n))) {
        found.push(Reason::Number);
    }
    if same_currency && item.open == tx.amount.abs() {
        found.push(Reason::Amount);
    }
    let name = plain(&item.name);
    if name.len() > 2 && tx.counterparty_name.as_ref().is_some_and(|n| plain(n) == name) {
        found.push(Reason::Name);
    }
    if item.iban.is_some() && item.iban == tx.counterparty_iban.as_deref().map(super::iban::normalize_iban) {
        found.push(Reason::Iban);
    }
    found
}

fn suggest(tx: &bank_transaction::Model, open: &OpenItems) -> Vec<Suggestion> {
    let incoming = tx.amount > Decimal::ZERO;
    let mut found: Vec<Suggestion> = Vec::new();
    for item in if incoming { &open.incoming } else { &open.outgoing } {
        let same_currency = item.currency_id == open.currency_id;
        let why = reasons(tx, item, same_currency);
        let has = |r| why.contains(&r);
        let named = has(Reason::Reference) || has(Reason::Number);
        // Nobody pays an invoice before it exists.
        if why.is_empty() || (item.date > tx.transaction_date && !named) {
            continue;
        }
        // The amount alone decides nothing, and neither does a payer with several invoices.
        let certain = incoming && same_currency && item.date <= tx.transaction_date
            && (has(Reason::Reference) && tx.amount <= item.open
                || has(Reason::Amount) && has(Reason::Number) && item.number.as_deref().is_some_and(distinct)
                || has(Reason::Amount) && has(Reason::Name));
        found.push(suggestion(item, why, certain));
    }
    // The same evidence for two invoices is none.
    let certain = found.iter().filter(|s| s.certain).count();
    let best = found.iter().filter(|s| s.certain && s.reasons.contains(&Reason::Reference)).count();
    for s in &mut found {
        s.certain &= certain == 1 || (best == 1 && s.reasons.contains(&Reason::Reference));
    }

    for (item, amount) in &open.entries {
        let near = item.date.abs_diff_days(tx.transaction_date) <= NEAR;
        if near && *amount == tx.amount && item.currency_id == open.currency_id {
            // It may be booked already, so nothing may be booked without asking.
            found.iter_mut().for_each(|s| s.certain = false);
            found.push(suggestion(item, vec![Reason::AlreadyBooked, Reason::Amount], false));
        }
    }
    for (id, _) in open.accounts_for(tx) {
        let Some(label) = open.account_names.get(&id) else { continue };
        found.push(Suggestion {
            target_type: "account", target_id: id, label: label.clone(), open_amount: None, currency_id: None,
            date: None, reasons: vec![Reason::UsedBefore], certain: false,
        });
    }
    let weight = |s: &Suggestion| s.reasons.iter().map(|r| match r {
        Reason::AlreadyBooked => 9,
        Reason::Reference => 8,
        Reason::Number => 6,
        Reason::Amount => 3,
        Reason::Name | Reason::Iban => 2,
        Reason::UsedBefore => 1,
    }).sum::<u32>();
    found.sort_by_key(|s| std::cmp::Reverse((s.certain, weight(s))));
    found.truncate(MOST);
    found
}

trait DaysBetween {
    fn abs_diff_days(self, other: Self) -> u64;
}

impl DaysBetween for chrono::NaiveDate {
    fn abs_diff_days(self, other: Self) -> u64 {
        (self - other).num_days().unsigned_abs()
    }
}

fn suggestion(item: &Item, reasons: Vec<Reason>, certain: bool) -> Suggestion {
    Suggestion {
        target_type: item.kind,
        target_id: item.id.clone(),
        label: item.label.clone(),
        open_amount: Some(item.open),
        currency_id: Some(item.currency_id.clone()),
        date: Some(item.date),
        reasons,
        certain,
    }
}

async fn bank(db: &DatabaseConnection, id: &str) -> Result<bank_account::Model, AppError> {
    let found = BankAccountRepo::find_by_id(db, id).await.map_err(db_err)?;
    found.ok_or_else(|| AppError::NotFound("Bank account not found".into()))
}

impl BankReconciliationService {
    pub async fn suggestions(db: &DatabaseConnection, transaction_id: &str) -> Result<Vec<Suggestion>, AppError> {
        let tx = BankTransactionRepo::find_by_id(db, transaction_id).await.map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Transaction not found".into()))?;
        let bank = bank(db, &tx.bank_account_id).await?;
        let open = OpenItems::load(db, &bank, (tx.transaction_date, tx.transaction_date)).await?;
        Ok(suggest(&tx, &open))
    }

    /// All open invoices, expenses and salaries, to choose from by hand.
    pub async fn open_items(db: &DatabaseConnection) -> Result<Vec<Suggestion>, AppError> {
        Ok(OpenItems::payable(db).await?.iter().map(|item| suggestion(item, vec![], false)).collect())
    }

    /// All unmatched transactions of an account with what they could be.
    pub async fn open_suggestions(
        db: &DatabaseConnection,
        bank_account_id: &str,
    ) -> Result<Vec<(bank_transaction::Model, Vec<Suggestion>)>, AppError> {
        let bank = bank(db, bank_account_id).await?;
        let transactions = BankTransactionRepo::find_unmatched_by_account(db, bank_account_id).await.map_err(db_err)?;
        let (Some(first), Some(last)) = (transactions.first(), transactions.last()) else { return Ok(vec![]) };
        let open = OpenItems::load(db, &bank, (first.transaction_date, last.transaction_date)).await?;
        Ok(transactions.into_iter().map(|tx| { let found = suggest(&tx, &open); (tx, found) }).collect())
    }

    /// Match what is certain and say for the rest what it could be.
    pub async fn auto_match(
        db: &DatabaseConnection,
        bank_account_id: &str,
        user_id: &str,
    ) -> Result<AutoMatched, AppError> {
        let bank = bank(db, bank_account_id).await?;
        if bank.account_id.is_none() {
            return Err(AppError::Refused {
                code: "bank_no_ledger_account",
                message: "Bank account has no linked ledger account".into(),
            });
        }
        let transactions = BankTransactionRepo::find_unmatched_by_account(db, bank_account_id).await.map_err(db_err)?;
        let mut done = AutoMatched { matched: vec![], open: vec![] };
        let (Some(first), Some(last)) = (transactions.first(), transactions.last()) else { return Ok(done) };
        let mut open = OpenItems::load(db, &bank, (first.transaction_date, last.transaction_date)).await?;
        for tx in transactions {
            let found = suggest(&tx, &open);
            let certain = found.iter().find(|s| s.certain).cloned();
            let matched = match &certain {
                Some(s) => Self::manual_match(db, &tx.id, s.target_type, &s.target_id, user_id).await.ok(),
                None => None,
            };
            let (Some(matched), Some(certain)) = (matched, certain) else {
                done.open.push((tx, found));
                continue;
            };
            for item in &mut open.incoming {
                if item.id == certain.target_id {
                    item.open -= tx.amount;
                }
            }
            open.incoming.retain(|item| item.open > Decimal::ZERO);
            done.matched.push((matched, certain));
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_number_as_people_write_it() {
        for text in ["Rechnung RE-2031-001", "re 2031 001 danke", "RE2031001", "Zahlung (RE-2031-001)"] {
            assert!(names_number(text, "RE-2031-001"), "{text}");
        }
        for text in ["RE-2031-0012", "RE-2031-01", "2031", ""] {
            assert!(!names_number(text, "RE-2031-001"), "{text}");
        }
        assert!(distinct("RE-2031-001") && !distinct("1001"));
    }
}
