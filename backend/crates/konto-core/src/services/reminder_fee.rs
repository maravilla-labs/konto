//! Booking and waiving a reminder fee. The fee is part of the consideration for
//! what was sold (ESTV, MWST-Info Steuerobjekt, "Mahnspesen"), so it carries the
//! VAT rates of the invoice.

use konto_common::error::AppError;
use konto_db::entities::{account, dunning_entry, invoice, invoice_line, vat_rate};
use konto_db::repository::account_repo::AccountRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::account_role::AccountRole;
use super::chart_service::ChartKind;
use super::invoice_balance::balance;
use super::journal_service::{JournalLineInput, JournalService};
use super::sales_booking::{self, round, Direction, SalesLine};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

async fn account(db: &DatabaseConnection, number: i32) -> Result<account::Model, AppError> {
    AccountRepo::find_by_number(db, number).await.map_err(db_err)?
        .ok_or_else(|| AppError::Validation(format!("The fee cannot be booked: there is no account {number}.")))
}

/// Receivable, income (3680, other revenue, in the Swiss chart) and VAT owed.
pub(super) struct Accounts {
    receivable: account::Model,
    income: account::Model,
    vat: account::Model,
}

pub(super) async fn accounts(db: &DatabaseConnection) -> Result<Accounts, AppError> {
    // German charts name their accounts by role; 3680 means something else there.
    let income = match ChartKind::of(db).await? {
        // The chosen account, else 8590 or 8000 where the chart has them.
        ChartKind::Swiss => match AccountRole::ReminderFees.find(db).await? {
            Some(chosen) => chosen,
            None => account(db, 3680).await?,
        },
        _ => AccountRole::ReminderFees.account(db).await?,
    };
    Ok(Accounts {
        receivable: AccountRole::Receivables.account(db).await?,
        income,
        vat: AccountRole::VatOwed.account(db).await?,
    })
}

/// The fee as the customer pays it, split by what the invoice sold at which rate.
pub(super) async fn book(
    db: &DatabaseConnection,
    invoice: &invoice::Model,
    fee: Decimal,
    accounts: &Accounts,
    text: &str,
    user_id: Option<&str>,
) -> Result<String, AppError> {
    let lines = invoice_line::Entity::find()
        .filter(invoice_line::Column::InvoiceId.eq(&invoice.id))
        .all(db)
        .await
        .map_err(db_err)?;
    let mut sold: Vec<(Option<String>, Decimal)> = Vec::new();
    for line in lines {
        let gross = line.line_total + line.vat_amount;
        match sold.iter_mut().find(|s| s.0 == line.vat_rate_id) {
            Some(found) => found.1 += gross,
            None => sold.push((line.vat_rate_id, gross)),
        }
    }
    sold.retain(|s| s.1 > Decimal::ZERO);
    if sold.is_empty() {
        sold.push((None, Decimal::ONE));
    }
    let whole: Decimal = sold.iter().map(|s| s.1).sum();
    let (count, mut rest, mut vat) = (sold.len(), fee, Decimal::ZERO);
    let mut booked = Vec::new();
    for (index, (rate_id, gross)) in sold.into_iter().enumerate() {
        let share = if index + 1 == count { rest } else { round(fee * gross / whole) };
        rest -= share;
        let rate = match &rate_id {
            Some(id) => vat_rate::Entity::find_by_id(id).one(db).await.map_err(db_err)?.map_or(Decimal::ZERO, |r| r.rate),
            None => Decimal::ZERO,
        };
        let tax = round(share * rate / (Decimal::ONE_HUNDRED + rate));
        vat += tax;
        booked.push(SalesLine {
            account_id: accounts.income.id.clone(),
            net: share - tax,
            description: text.to_string(),
            vat_rate_id: rate_id,
        });
    }
    let vat = sales_booking::vat_by_account(db, &accounts.vat.id, &booked, vat).await?;
    let lines = sales_booking::journal_lines(Direction::Invoice, &accounts.receivable.id, vat, booked, None);
    // The fee of a level is in the company's currency, whatever the invoice is in.
    post(db, text, invoice.invoice_number.clone(), user_id, lines).await
}

async fn post(
    db: &impl ConnectionTrait,
    text: &str,
    reference: Option<String>,
    user_id: Option<&str>,
    lines: Vec<JournalLineInput>,
) -> Result<String, AppError> {
    let (entry, _) = JournalService::create(
        db, chrono::Local::now().date_naive(), text, reference, None, None, user_id.map(str::to_string), lines,
    )
    .await?;
    JournalService::post_entry(db, &entry.id).await?;
    Ok(entry.id)
}

/// Gives up what is open of the fees and books it back. Returns the amount.
pub async fn waive(db: &DatabaseConnection, invoice_id: &str, user_id: &str) -> Result<Decimal, AppError> {
    let _settling = super::settling_lock::lock_settling().await;
    let txn = db.begin().await.map_err(db_err)?;
    let inv = super::invoice_service::InvoiceService::get_invoice_model(&txn, invoice_id).await?;
    let waived = waive_open(&txn, &inv, user_id).await?;
    if waived.is_zero() {
        return Err(AppError::Validation("No reminder fee of this invoice is open.".into()));
    }
    txn.commit().await.map_err(db_err)?;
    Ok(waived)
}

/// Books back this much of one fee.
pub(super) async fn book_back(
    db: &impl ConnectionTrait,
    entry: &dunning_entry::Model,
    amount: Decimal,
    user_id: &str,
) -> Result<(), AppError> {
    let (booked, lines) = JournalService::get_by_id(db, entry.journal_entry_id.as_deref().unwrap_or_default()).await?;
    // Reversed in the journal already: nothing left to book back.
    if !super::journal_reversal::in_effect(db, &booked).await? {
        return Ok(());
    }
    // The same lines the other way round, for the part that is given up.
    let part = |line: Decimal| round(line * amount / entry.fee_amount);
    let mut back: Vec<JournalLineInput> = lines.iter()
        .map(|l| JournalLineInput {
            account_id: l.account_id.clone(),
            debit_amount: part(l.credit_amount),
            credit_amount: part(l.debit_amount),
            description: l.description.clone(),
            vat_rate_id: l.vat_rate_id.clone(),
        })
        .collect();
    // A centime from rounding goes to the first revenue line.
    let off: Decimal = back.iter().map(|l| l.debit_amount - l.credit_amount).sum();
    if let Some(line) = back.iter_mut().find(|l| l.debit_amount > Decimal::ZERO) {
        line.debit_amount -= off;
    }
    post(db, &format!("Waived: {}", booked.description), booked.reference, Some(user_id), back).await?;
    Ok(())
}

pub(super) async fn waive_open(db: &impl ConnectionTrait, inv: &invoice::Model, user_id: &str) -> Result<Decimal, AppError> {
    let state = balance(db, inv).await?;
    let entries = dunning_entry::Entity::find()
        .filter(dunning_entry::Column::InvoiceId.eq(&inv.id))
        .filter(dunning_entry::Column::JournalEntryId.is_not_null())
        .filter(dunning_entry::Column::FeeCheck.is_null())
        .order_by_asc(dunning_entry::Column::SentAt)
        .all(db)
        .await
        .map_err(db_err)?;
    // Payments settle the oldest fees first.
    let mut paid = state.fee_paid;
    let mut total = Decimal::ZERO;
    for entry in entries {
        let left = entry.fee_amount - entry.waived_amount;
        let covered = left.min(paid);
        paid -= covered;
        let open = (left - covered).min(state.fee_open - total);
        if open <= Decimal::ZERO {
            continue;
        }
        book_back(db, &entry, open, user_id).await?;
        total += open;
        let waived = entry.waived_amount + open;
        let mut model: dunning_entry::ActiveModel = entry.into();
        model.waived_amount = Set(waived);
        model.update(db).await.map_err(db_err)?;
    }
    Ok(total)
}
