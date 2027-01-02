use chrono::{Datelike, NaiveDate};
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{currency, journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::{HashMap, HashSet};

use super::accounts_import::Chart;
use super::journal_carried::check_carried;
use super::journal_lookup::{ledger_currency, FiscalYears, VatCodes};
use super::journal_xlsx::{parse_journal_xlsx, vat_side, Booking, Side};
use super::opening_import::opening_entry;
use super::outcome::ImportOutcome;
use crate::services::chart_service::ChartKind;
use crate::services::journal_service::{JournalLineInput, JournalService};

/// Counter accounts of the year-opening rows.
const OPENING: [i32; 2] = [9100, 9901];
/// Counter account of the year-end result.
const RESULT: i32 = 9200;

const ALREADY: &str = "already in the ledger";
const ZERO: &str = "amount is zero";
const CARRIED: &str = "year-opening rows; balances carry over from the bookings before";
const RESULT_MOVE: &str = "year-end result moved to 2979/2970; closing the fiscal year does this";

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Same reference, date and accounts: what identifies a booking without an Id.
type Key = (Option<String>, NaiveDate, String, String);

/// What the ledger already holds from bexio.
struct Existing {
    ids: HashMap<i32, journal_entry::Model>,
    /// Entries without a bexio Id, from imports before the Id was kept.
    without_id: HashMap<Key, Vec<(journal_entry::Model, Decimal)>>,
}

impl Existing {
    async fn load(db: &DatabaseConnection, refs: &HashSet<String>) -> Result<Self, AppError> {
        let mut ids = HashMap::new();
        let mut without_id: HashMap<Key, Vec<_>> = HashMap::new();
        let entries = journal_entry::Entity::find()
            .find_with_related(journal_line::Entity)
            .all(db)
            .await
            .map_err(db_err)?;
        for (entry, lines) in entries {
            if let Some(id) = entry.bexio_id {
                ids.insert(id, entry);
                continue;
            }
            let known = entry.reference.as_ref().is_some_and(|r| refs.contains(r));
            if !known || entry.status == JournalStatus::Reversed.as_str() {
                continue;
            }
            let debit = lines.iter().find(|l| !l.debit_amount.is_zero());
            let credit = lines.iter().find(|l| !l.credit_amount.is_zero());
            if let (2, Some(d), Some(c)) = (lines.len(), debit, credit) {
                let key =
                    (entry.reference.clone(), entry.date, d.account_id.clone(), c.account_id.clone());
                without_id.entry(key).or_default().push((entry, d.debit_amount));
            }
        }
        Ok(Self { ids, without_id })
    }
}

pub async fn execute_journal_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let rows = parse_journal_xlsx(data)?;
    let mut out = ImportOutcome::new(rows.len());
    let (currency_code, _) = ledger_currency(db).await?;

    let mut bookings = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        let label = row.bexio_id.map_or(format!("Row {}", i + 2), |id| format!("Id {id}"));
        match Booking::from_row(row, &currency_code) {
            Ok(b) => bookings.push(b),
            Err(e) => out.error(format!("{label}: {e}")),
        }
    }
    bookings.sort_by_key(|b| (b.date, b.bexio_id));

    let refs = bookings.iter().filter_map(|b| b.reference.clone()).collect();
    let mut existing = Existing::load(db, &refs).await?;
    let opening = opening_entry(db).await?;
    if let Some((date, _)) = opening {
        refuse_older_than(date, &bookings, &existing)?;
    }
    let entered_by_hand = opening.filter(|(_, by_hand)| *by_hand).map(|(date, _)| date);

    // From the first real booking on, balances build up by themselves. Only
    // opening rows at the very start of the books bring in anything new.
    let first = bookings
        .iter()
        .filter(|b| !b.touches(&OPENING) && !b.amount.is_zero())
        .map(|b| b.date)
        .chain(first_posted(db).await?)
        .min();
    let is_carried = |b: &Booking| {
        b.touches(&OPENING) && (entered_by_hand.is_some() || first.is_some_and(|f| b.date > f))
    };
    let carried: Vec<Booking> = bookings
        .iter()
        .filter(|b| is_carried(b) && entered_by_hand.is_none_or(|d| b.date > d))
        .cloned()
        .collect();

    if ChartKind::of(db).await?.is_german() {
        return Err(AppError::Validation("This journal format belongs to Swiss books".into()));
    }
    let mut chart = Chart::load(db).await?;
    let mut vat = VatCodes::load(db).await?;
    let mut years = FiscalYears::load(db).await?;
    let currencies: HashMap<String, String> = currency::Entity::find()
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .map(|c| (c.code, c.id))
        .collect();
    let mut seen = HashSet::new();

    for b in bookings {
        let label = b.label();
        if b.bexio_id.is_some_and(|id| !seen.insert(id)) {
            out.error(format!("{label}: this Id is in the file twice, only the first row is used"));
            continue;
        }
        if let Some(entry) = b.bexio_id.and_then(|id| existing.ids.get(&id)) {
            // An interrupted import may have left it as a draft.
            if entry.status == JournalStatus::Draft.as_str() {
                JournalService::post_entry(db, &entry.id).await?;
            }
            out.skip(ALREADY, label);
            continue;
        }
        if b.amount.is_zero() {
            out.skip(ZERO, label);
            continue;
        }
        if is_carried(&b) {
            out.skip(CARRIED, label);
            continue;
        }
        let moves_result = matches!((b.debit.0, b.credit.0), (2970, 2979) | (2979, 2970))
            && first.is_some_and(|f| b.date.year() > f.year());
        if b.touches(&[RESULT]) || moves_result {
            out.skip(RESULT_MOVE, label);
            continue;
        }

        let debit = chart.ensure(db, b.debit.0, &b.debit.1, &mut out).await?;
        let credit = chart.ensure(db, b.credit.0, &b.credit.1, &mut out).await?;
        let key = (b.reference.clone(), b.date, debit.clone(), credit.clone());
        if let Some(same) = existing.without_id.get_mut(&key) {
            if let Some(i) = same.iter().position(|(_, amount)| *amount == b.amount) {
                let (entry, _) = same.remove(i);
                adopt(db, entry, b.bexio_id).await?;
                out.skip(ALREADY, label);
                continue;
            }
            let entered = b.foreign.as_ref().map(|f| f.1);
            if same.iter().any(|(_, amount)| Some(*amount) == entered) {
                out.error(format!(
                    "{label}: an earlier import booked this in the wrong currency ({}); \
                     reverse that entry, then import again",
                    entered.unwrap_or_default()
                ));
                continue;
            }
        }

        let result = async {
            years.ensure(db, b.date, &mut out).await?;
            book(db, &b, debit, credit, &mut vat, &currencies, &mut out).await
        };
        match result.await {
            Ok(()) => out.imported += 1,
            Err(e) => out.error(format!("{label}: {e}")),
        }
    }

    check_carried(db, &carried, &mut out).await?;
    Ok(out)
}

async fn book(
    db: &DatabaseConnection,
    b: &Booking,
    debit: String,
    credit: String,
    vat: &mut VatCodes,
    currencies: &HashMap<String, String>,
    out: &mut ImportOutcome,
) -> Result<(), AppError> {
    let side = vat_side(b.debit.0, b.credit.0);
    let vat_id = match (&b.vat, side) {
        (Some(label), Some(_)) => Some(vat.ensure(db, label, out).await?),
        _ => None,
    };
    let line = |account_id, d, c, this| JournalLineInput {
        account_id,
        debit_amount: d,
        credit_amount: c,
        description: Some(b.text.clone()),
        vat_rate_id: vat_id.clone().filter(|_| side == Some(this)),
    };
    let lines = vec![
        line(debit, b.amount, Decimal::ZERO, Side::Debit),
        line(credit, Decimal::ZERO, b.amount, Side::Credit),
    ];

    let mut currency_id = None;
    if let Some((code, _, _)) = &b.foreign {
        currency_id = currencies.get(code).cloned();
        if currency_id.is_none() {
            out.note(format!("{}: currency {code} is not set up, only the base amount is kept", b.label()));
        }
    }
    let rate = b.foreign.as_ref().filter(|_| currency_id.is_some()).map(|f| f.2);

    let (entry, lines) = JournalService::create(
        db, b.date, &b.text, b.reference.clone(), currency_id, rate, None, lines,
    )
    .await?;
    // The amount in foreign currency as bexio shows it, not recomputed from the rate.
    if let (Some((_, amount, _)), Some(_)) = (&b.foreign, rate) {
        for l in lines {
            let mut l: journal_line::ActiveModel = l.into();
            l.currency_amount = Set(Some(*amount));
            l.update(db).await.map_err(db_err)?;
        }
    }
    adopt(db, entry, b.bexio_id).await
}

/// Remembers the bexio Id on an entry and makes sure it is posted.
async fn adopt(
    db: &DatabaseConnection,
    entry: journal_entry::Model,
    bexio_id: Option<i32>,
) -> Result<(), AppError> {
    let (id, draft) = (entry.id.clone(), entry.status == JournalStatus::Draft.as_str());
    let mut entry: journal_entry::ActiveModel = entry.into();
    entry.bexio_id = Set(bexio_id);
    entry.update(db).await.map_err(db_err)?;
    if draft {
        JournalService::post_entry(db, &id).await?;
    }
    Ok(())
}

async fn first_posted(db: &DatabaseConnection) -> Result<Option<NaiveDate>, AppError> {
    let entry = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .order_by_asc(journal_entry::Column::Date)
        .one(db)
        .await
        .map_err(db_err)?;
    Ok(entry.map(|e| e.date))
}

/// Opening balances already contain everything before them. Adding older
/// bookings on top would count those twice.
fn refuse_older_than(
    opening: NaiveDate,
    bookings: &[Booking],
    existing: &Existing,
) -> Result<(), AppError> {
    let new = |b: &&Booking| {
        !b.amount.is_zero() && b.bexio_id.is_none_or(|id| !existing.ids.contains_key(&id))
    };
    match bookings.iter().filter(new).find(|b| b.date < opening) {
        Some(b) => Err(AppError::Validation(format!(
            "The ledger starts with opening balances on {opening}. {} is older ({}) and is \
             already contained in them. Nothing was imported.",
            b.label(),
            b.date
        ))),
        None => Ok(()),
    }
}
