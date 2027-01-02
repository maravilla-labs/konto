use chrono::NaiveDate;
use konto_common::enums::{AccountType, JournalStatus};
use konto_common::error::AppError;
use konto_db::entities::{journal_entry, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;
use std::collections::BTreeMap;

use super::accounts_import::Chart;
use super::journal_lookup::FiscalYears;
use super::outcome::ImportOutcome;
use super::table::{parse_account, parse_amount, parse_date, Table};
use crate::services::account_role::AccountRole;
use crate::services::chart_service::ChartKind;
use crate::services::journal_service::{JournalLineInput, JournalService};

pub(crate) const REFERENCE: &str = "OPENING-";

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// One balance sheet account on the first day in Konto.
#[derive(Debug, Serialize, Clone)]
pub struct OpeningRow {
    pub date: Option<String>,
    pub account: Option<String>,
    pub name: Option<String>,
    pub debit: Option<String>,
    pub credit: Option<String>,
}

pub fn parse_opening(data: &[u8]) -> Result<Vec<OpeningRow>, AppError> {
    let table = Table::read(data)?;
    let (date, account) = (["Datum", "Date"], ["Konto", "Account"]);
    let (debit, credit) = (["Soll", "Debit"], ["Haben", "Credit"]);
    for names in [&date, &account, &debit, &credit] {
        table.require(names)?;
    }
    let rows = table.rows.iter().map(|row| OpeningRow {
        date: table.get(row, &date),
        account: table.get(row, &account),
        name: table.get(row, &["Bezeichnung", "Name"]),
        debit: table.get(row, &debit),
        credit: table.get(row, &credit),
    });
    Ok(rows.collect())
}

/// Date of the opening balances the ledger starts with, and whether they were
/// entered here (`true`) or came with a bexio journal (`false`).
pub async fn opening_entry(db: &DatabaseConnection) -> Result<Option<(NaiveDate, bool)>, AppError> {
    let posted = journal_entry::Column::Status.eq(JournalStatus::Posted.as_str());
    let entered = journal_entry::Entity::find()
        .filter(posted.clone())
        .filter(journal_entry::Column::Reference.starts_with(REFERENCE))
        .one(db)
        .await
        .map_err(db_err)?;
    if let Some(entry) = entered {
        return Ok(Some((entry.date, true)));
    }
    let Some(opening) = AccountRole::OpeningBalance.find(db).await? else { return Ok(None) };
    let imported = journal_line::Entity::find()
        .find_also_related(journal_entry::Entity)
        .filter(posted)
        .filter(journal_line::Column::AccountId.eq(opening.id))
        .order_by_asc(journal_entry::Column::Date)
        .one(db)
        .await
        .map_err(db_err)?;
    Ok(imported.and_then(|(_, entry)| entry).map(|e| (e.date, false)))
}

/// Books the opening balances as one balanced, posted entry, or nothing at all.
pub async fn execute_opening_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let rows = parse_opening(data)?;
    let mut out = ImportOutcome::new(rows.len());
    if let Some((date, _)) = opening_entry(db).await? {
        return Err(AppError::Validation(format!(
            "The ledger already has opening balances on {date}. Reverse that entry first."
        )));
    }

    let kind = ChartKind::of(db).await?;
    let mut date = None;
    let mut balances: BTreeMap<i32, (String, Decimal)> = BTreeMap::new();
    let mut booked = 0;
    for (i, row) in rows.into_iter().enumerate() {
        let label = format!("Row {}", i + 2);
        match parse_row(&row, kind) {
            Ok((d, _, _, _)) if date.is_some_and(|first| first != d) => {
                out.error(format!("{label}: all rows need the same date"));
            }
            Ok((d, number, name, balance)) => {
                date = Some(d);
                if balance.is_zero() {
                    out.skip("balance is zero", number.to_string());
                    continue;
                }
                booked += 1;
                balances.entry(number).or_insert((name, Decimal::ZERO)).1 += balance;
            }
            Err(e) => out.error(format!("{label}: {e}")),
        }
    }
    balances.retain(|_, (_, b)| !b.is_zero());
    let Some(date) = date.filter(|_| out.errors == 0 && !balances.is_empty()) else {
        out.note("Nothing was booked. Correct the file and import it again.");
        return Ok(out);
    };

    let difference: Decimal = balances.values().map(|(_, b)| *b).sum();
    if !difference.is_zero() {
        let accounts = if kind.is_german() {
            let retained = AccountRole::RetainedEarnings.account(db).await?;
            kind.show(retained.number)
        } else {
            "2979 or 2970".to_string()
        };
        return Err(AppError::Validation(format!(
            "Debit and credit differ by {difference}. The result of the last year must be \
             included in {accounts}."
        )));
    }
    let older = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .filter(journal_entry::Column::Date.lt(date))
        .one(db)
        .await
        .map_err(db_err)?;
    if let Some(entry) = older {
        return Err(AppError::Validation(format!(
            "The ledger already has bookings before {date} (for example on {}). Their balances \
             carry over by themselves, opening balances would count them twice.",
            entry.date
        )));
    }

    FiscalYears::load(db).await?.ensure(db, date, &mut out).await?;
    let mut chart = Chart::load(db).await?;
    let mut open_items = Vec::new();
    for role in [AccountRole::Receivables, AccountRole::Payables] {
        open_items.extend(role.find(db).await?.map(|a| a.number));
    }
    let mut lines = Vec::new();
    for (number, (name, balance)) in balances {
        lines.push(JournalLineInput {
            account_id: chart.ensure(db, number, &name, &mut out).await?,
            debit_amount: balance.max(Decimal::ZERO),
            credit_amount: (-balance).max(Decimal::ZERO),
            description: Some("Eröffnungsbilanz".to_string()),
            vat_rate_id: None,
        });
        if open_items.contains(&number) {
            out.note(format!("Account {number}: import the open items behind {} next", balance.abs()));
        }
    }
    let reference = Some(format!("{REFERENCE}{date}"));
    let (entry, _) =
        JournalService::create(db, date, "Eröffnungsbilanz", reference, None, None, None, lines)
            .await?;
    JournalService::post_entry(db, &entry.id).await?;
    out.imported = booked;
    Ok(out)
}

/// Date, account number, name and balance (debit positive).
fn parse_row(row: &OpeningRow, kind: ChartKind) -> Result<(NaiveDate, i32, String, Decimal), String> {
    let date = row.date.as_deref().and_then(parse_date).ok_or("invalid date")?;
    let account = row.account.as_deref().unwrap_or_default();
    let (number, label) =
        parse_account(account).ok_or_else(|| format!("invalid account '{account}'"))?;
    let german = matches!(
        kind.classify(number).0,
        AccountType::Asset | AccountType::Liability | AccountType::Equity
    );
    if kind.is_german() && !german {
        return Err(format!("{} is not a balance sheet account", kind.show(number)));
    }
    if !kind.is_german() && !(1000..3000).contains(&number) {
        return Err(format!("{number} is not a balance sheet account (1000 to 2999)"));
    }
    let amount = |v: &Option<String>| match v.as_deref() {
        None => Ok(Decimal::ZERO),
        Some(s) => parse_amount(s)
            .filter(|a| *a == a.round_dp(2))
            .ok_or_else(|| format!("invalid amount '{s}'")),
    };
    let name = row.name.clone().unwrap_or(label);
    Ok((date, number, name, amount(&row.debit)? - amount(&row.credit)?))
}
