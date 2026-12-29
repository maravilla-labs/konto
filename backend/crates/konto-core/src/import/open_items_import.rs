use chrono::NaiveDate;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{currency, journal_entry};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;

use super::accounts_import::Chart;
use super::contacts_import::ContactIndex;
use super::journal_lookup::ledger_currency;
use super::open_items_documents::{add_customer_item, add_supplier_item, Item};
use super::opening_import::opening_entry;
use super::outcome::ImportOutcome;
use super::table::{parse_amount, parse_date, Table};
use crate::services::report_service::ReportService;

const RECEIVABLE: i32 = 1100;
const PAYABLE: i32 = 2000;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// An unpaid customer or supplier invoice from before the first day in Konto.
#[derive(Debug, Serialize, Clone)]
pub struct OpenItemRow {
    pub kind: Option<String>,
    pub number: Option<String>,
    pub contact_number: Option<String>,
    pub contact: Option<String>,
    pub date: Option<String>,
    pub due_date: Option<String>,
    pub open_amount: Option<String>,
    pub currency: Option<String>,
    pub exchange_rate: Option<String>,
    pub description: Option<String>,
}

pub fn parse_open_items(data: &[u8]) -> Result<Vec<OpenItemRow>, AppError> {
    let table = Table::read(data)?;
    let (kind, number) = (["Typ", "Type"], ["Nummer", "Number"]);
    let (contact, amount) = (["Kontakt", "Contact"], ["Offener Betrag", "Open amount"]);
    let date = ["Datum", "Date"];
    for names in [&kind, &number, &contact, &amount, &date] {
        table.require(names)?;
    }
    let rows = table.rows.iter().map(|row| OpenItemRow {
        kind: table.get(row, &kind),
        number: table.get(row, &number),
        contact_number: table.get(row, &["Kontakt-Nr", "Contact number"]),
        contact: table.get(row, &contact),
        date: table.get(row, &date),
        due_date: table.get(row, &["Fällig am", "Due date"]),
        open_amount: table.get(row, &amount),
        currency: table.get(row, &["Währung", "Currency"]),
        exchange_rate: table.get(row, &["Kurs", "Exchange rate"]),
        description: table.get(row, &["Beschreibung", "Description"]),
    });
    Ok(rows.collect())
}

/// Creates the documents behind the balances of 1100 and 2000, so that they can
/// be paid and dunned. Revenue, expense and VAT were booked in the old system;
/// the amounts are already in the opening balances, so balances do not change.
pub async fn execute_open_items_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let rows = parse_open_items(data)?;
    let mut out = ImportOutcome::new(rows.len());
    let start = match opening_entry(db).await? {
        Some((date, true)) => Some(date),
        _ => last_posted(db).await?,
    };
    let Some(start) = start else {
        return Err(AppError::Validation("Import the opening balances first".to_string()));
    };
    let contacts = ContactIndex::load(db).await?;
    let currencies = currency::Entity::find().all(db).await.map_err(db_err)?;
    let (_, ledger_currency_id) = ledger_currency(db).await?;
    let chart = Chart::load(db).await?;
    let receivable = chart
        .id(RECEIVABLE)
        .ok_or_else(|| AppError::Validation(format!("Account {RECEIVABLE} is missing")))?;

    let (mut customers, mut suppliers) = (Decimal::ZERO, Decimal::ZERO);
    for (i, row) in rows.into_iter().enumerate() {
        let label = format!("Row {} {}", i + 2, row.number.as_deref().unwrap_or_default());
        let item = match read_item(row, &contacts, &currencies) {
            Ok(item) => item,
            Err(e) => {
                out.error(format!("{label}: {e}"));
                continue;
            }
        };
        let booked = if item.customer {
            add_customer_item(db, &item, start, receivable, &ledger_currency_id, &mut out).await
        } else {
            add_supplier_item(db, &item, &ledger_currency_id).await
        };
        match booked {
            Ok(added) => {
                *if item.customer { &mut customers } else { &mut suppliers } += item.base();
                if added {
                    out.imported += 1;
                } else {
                    out.skip("already in Konto", item.number);
                }
            }
            Err(e) => out.error(format!("{label}: {e}")),
        }
    }

    let balances = ReportService::trial_balance(db, Some(start)).await?;
    let balance = |n| balances.iter().find(|r| r.account_number == n).map_or(Decimal::ZERO, |r| r.balance);
    for (account, open, items) in
        [(RECEIVABLE, balance(RECEIVABLE), customers), (PAYABLE, -balance(PAYABLE), suppliers)]
    {
        if open != items {
            out.note(format!(
                "Account {account} is {open} on {start}, the open items in this file add up to {items}"
            ));
        }
    }
    Ok(out)
}

fn read_item(
    row: OpenItemRow,
    contacts: &ContactIndex,
    currencies: &[currency::Model],
) -> Result<Item, String> {
    let customer = match row.kind.unwrap_or_default().to_lowercase().as_str() {
        "kunde" | "debitor" | "customer" => true,
        "lieferant" | "kreditor" | "supplier" => false,
        other => return Err(format!("type '{other}' must be Kunde or Lieferant")),
    };
    let number = row.number.ok_or("no number")?;
    let contact_id = contacts
        .find(row.contact_number.as_deref(), row.contact.as_deref())?
        .ok_or("no contact")?;
    let date = row.date.as_deref().and_then(parse_date).ok_or("invalid date")?;
    let due = match row.due_date {
        Some(d) => parse_date(&d).ok_or_else(|| format!("invalid due date '{d}'"))?,
        None => date,
    };
    let open = row
        .open_amount
        .as_deref()
        .and_then(parse_amount)
        .filter(|a| *a > Decimal::ZERO && *a == a.round_dp(2))
        .ok_or("the open amount must be a positive number")?;
    let foreign = match row.currency {
        None => None,
        Some(code) => {
            let c = currencies
                .iter()
                .find(|c| c.code == code)
                .ok_or_else(|| format!("currency {code} is not set up"))?;
            if c.is_primary {
                None
            } else {
                let rate = row
                    .exchange_rate
                    .as_deref()
                    .and_then(parse_amount)
                    .filter(|r| *r > Decimal::ZERO)
                    .ok_or_else(|| format!("{code} needs the exchange rate used for the balance"))?;
                Some((code, c.id.clone(), rate))
            }
        }
    };
    let description = row.description.unwrap_or_else(|| number.clone());
    Ok(Item { customer, number, contact_id, date, due, open, foreign, description })
}

async fn last_posted(db: &DatabaseConnection) -> Result<Option<NaiveDate>, AppError> {
    let entry = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .order_by_desc(journal_entry::Column::Date)
        .one(db)
        .await
        .map_err(db_err)?;
    Ok(entry.map(|e| e.date))
}
