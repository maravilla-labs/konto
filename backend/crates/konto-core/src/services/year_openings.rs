//! Year-opening bookings that repeat balances the ledger already carries.
//!
//! The ledger is continuous: balances build up from the bookings. Books moved
//! from other software, or kept the classic way, open each year again against
//! the opening balance account (9100). Added on top, every balance would grow
//! year by year. Such bookings stay as they are and are left out of balances;
//! a person can have a single one counted again (`opening_decisions`).

use chrono::{NaiveDate, Utc};
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, journal_entry, journal_line, opening_decision};
use rust_decimal::Decimal;
use sea_orm::*;
use super::{books_service, journal_service};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::account_role::AccountRole;
use super::chart_service::ChartKind;
use crate::import::opening_import::REFERENCE;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct OpeningBooking {
    pub entry_id: String,
    pub date: NaiveDate,
    pub description: String,
    pub account_number: i32,
    pub account_name: String,
    /// Debit positive, on the account that is opened.
    pub amount: Decimal,
    pub counted: bool,
    /// A person said so; otherwise Konto decided.
    pub decided: bool,
}

/// An account whose opening does not equal what the bookings before add up to.
#[derive(Debug, Clone, Serialize)]
pub struct OpeningDifference {
    pub date: NaiveDate,
    pub account_id: String,
    pub account_number: i32,
    pub account_name: String,
    pub opening: Decimal,
    pub carried: Decimal,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Openings {
    /// Year openings after the books began, counted or not.
    pub bookings: Vec<OpeningBooking>,
    pub differences: Vec<OpeningDifference>,
}

impl Openings {
    pub fn left_out(&self) -> HashSet<String> {
        self.bookings.iter().filter(|b| !b.counted).map(|b| b.entry_id.clone()).collect()
    }
}

/// The accounts openings are booked against.
async fn counter_accounts(
    db: &DatabaseConnection,
    accounts: &HashMap<String, account::Model>,
) -> Result<HashSet<String>, AppError> {
    let mut found: HashSet<String> =
        AccountRole::OpeningBalance.find(db).await?.map(|a| a.id).into_iter().collect();
    if !ChartKind::of(db).await?.is_german() {
        // 9901 is the second counter account of the journals Konto imports.
        found.extend(accounts.values().filter(|a| matches!(a.number, 9100 | 9901)).map(|a| a.id.clone()));
    }
    Ok(found)
}

type Posted = (journal_entry::Model, Vec<journal_line::Model>);

async fn posted(db: &DatabaseConnection) -> Result<Vec<Posted>, AppError> {
    let mut entries = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .find_with_related(journal_line::Entity)
        .all(db)
        .await
        .map_err(db_err)?;
    entries.sort_by_key(|(e, _)| e.date);
    Ok(entries)
}

pub async fn find(db: &DatabaseConnection) -> Result<Openings, AppError> {
    let accounts: HashMap<String, account::Model> =
        account::Entity::find().all(db).await.map_err(db_err)?.into_iter().map(|a| (a.id.clone(), a)).collect();
    let counters = counter_accounts(db, &accounts).await?;
    let mut out = Openings::default();
    if counters.is_empty() {
        return Ok(out);
    }
    let on_counter = journal_line::Entity::find()
        .filter(journal_line::Column::AccountId.is_in(counters.iter().cloned()))
        .count(db)
        .await
        .map_err(db_err)?;
    if on_counter == 0 {
        return Ok(out);
    }
    let mut result_accounts = HashSet::new();
    for role in [AccountRole::RetainedEarnings, AccountRole::AnnualResult] {
        result_accounts.extend(role.find(db).await?.map(|a| a.id));
    }
    let decisions: HashMap<String, bool> = opening_decision::Entity::find()
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .map(|d| (d.journal_entry_id, d.counted))
        .collect();
    // Accounts that are opened and can be compared: not the result accounts,
    // which Konto works out from revenue and expenses.
    let compared = |id: &str| {
        !counters.contains(id)
            && !result_accounts.contains(id)
            && accounts.get(id).is_some_and(|a| matches!(a.account_type.as_str(), "asset" | "liability" | "equity"))
    };
    let is_opening = |(entry, lines): &&Posted| {
        // The opening balances Konto imported itself are the start of the books.
        !entry.reference.as_deref().is_some_and(|r| r.starts_with(REFERENCE))
            && lines.iter().any(|l| counters.contains(&l.account_id))
    };

    let entries = posted(db).await?;
    let mut carried: HashMap<&str, Decimal> = HashMap::new();
    for day in entries.chunk_by(|a, b| a.0.date == b.0.date) {
        let openings: Vec<&Posted> = day.iter().filter(is_opening).collect();
        let mut opened: BTreeMap<&str, Decimal> = BTreeMap::new();
        for line in openings.iter().flat_map(|(_, lines)| lines).filter(|l| compared(&l.account_id)) {
            *opened.entry(&line.account_id).or_default() += line.debit_amount - line.credit_amount;
        }
        // A repeated opening names accounts the ledger already knows. The first
        // opening of the books does not.
        let known = opened.keys().filter(|id| carried.contains_key(*id)).count();
        let repeats = !openings.is_empty()
            && !carried.is_empty()
            && (opened.is_empty() || known * 2 >= opened.len());
        let mut effective = carried.clone();
        for (entry, lines) in day {
            let opening = openings.iter().any(|(o, _)| o.id == entry.id);
            let decision = decisions.get(&entry.id).copied().filter(|_| opening);
            let counted = decision.unwrap_or(!(opening && repeats));
            if opening && (repeats || decision.is_some()) {
                out.bookings.push(booking(entry, lines, &accounts, &counters, counted, decision.is_some()));
            }
            if counted {
                for line in lines {
                    let amount = line.debit_amount - line.credit_amount;
                    *carried.entry(&line.account_id).or_default() += amount;
                    if opening {
                        *effective.entry(&line.account_id).or_default() += amount;
                    }
                }
            }
        }
        if repeats {
            let date = day[0].0.date;
            let ids: HashSet<&str> = opened
                .keys()
                .copied()
                .chain(effective.iter().filter(|(id, v)| compared(id) && !v.is_zero()).map(|(id, _)| *id))
                .collect();
            for id in ids {
                let opening = opened.get(id).copied().unwrap_or_default();
                let before = effective.get(id).copied().unwrap_or_default();
                if let (true, Some(a)) = (opening != before, accounts.get(id)) {
                    out.differences.push(OpeningDifference {
                        date,
                        account_id: a.id.clone(),
                        account_number: a.number,
                        account_name: a.name.clone(),
                        opening,
                        carried: before,
                    });
                }
            }
        }
    }
    out.differences.sort_by_key(|d| (d.date, d.account_number));
    Ok(out)
}

fn booking(
    entry: &journal_entry::Model,
    lines: &[journal_line::Model],
    accounts: &HashMap<String, account::Model>,
    counters: &HashSet<String>,
    counted: bool,
    decided: bool,
) -> OpeningBooking {
    let line = lines.iter().find(|l| !counters.contains(&l.account_id)).or_else(|| lines.first());
    let account = line.and_then(|l| accounts.get(&l.account_id));
    OpeningBooking {
        entry_id: entry.id.clone(),
        date: entry.date,
        description: entry.description.clone(),
        account_number: account.map_or(0, |a| a.number),
        account_name: account.map(|a| a.name.clone()).unwrap_or_default(),
        amount: line.map_or(Decimal::ZERO, |l| l.debit_amount - l.credit_amount),
        counted,
        decided,
    }
}

/// Has a year-opening booking counted, left out, or (`None`) lets Konto decide.
pub async fn decide(
    db: &DatabaseConnection,
    entry_id: &str,
    counted: Option<bool>,
    user_id: &str,
) -> Result<(), AppError> {
    let found = find(db).await?;
    let Some(booking) = found.bookings.iter().find(|b| b.entry_id == entry_id) else {
        return Err(AppError::NotFound("No year-opening booking with this id".into()));
    };
    // The decision changes balances, so closed and locked periods keep theirs.
    let txn = db.begin().await.map_err(db_err)?;
    journal_service::validate_fiscal_year(&txn, booking.date).await?;
    books_service::ensure_unlocked(&txn, booking.date).await?;
    opening_decision::Entity::delete_by_id(entry_id).exec(&txn).await.map_err(db_err)?;
    if let Some(counted) = counted {
        opening_decision::ActiveModel {
            journal_entry_id: Set(entry_id.to_string()),
            counted: Set(counted),
            decided_by: Set(Some(user_id.to_string())),
            decided_at: Set(Utc::now().naive_utc()),
        }
        .insert(&txn)
        .await
        .map_err(db_err)?;
    }
    txn.commit().await.map_err(db_err)
}
