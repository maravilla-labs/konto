//! The entries of a correction: what was booked for approval is taken back and
//! booked again, and the payment is put right if need be. Nothing is changed or
//! deleted in the journal.

use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{bank_match, company_setting, expense, journal_line, vat_rate};
use serde::Serialize;
use rust_decimal::Decimal;
use sea_orm::*;

use super::books_service;
use super::expense_booking;
use super::expense_difference;
use super::expense_foreign;
use super::journal_reversal;
use super::journal_service::{validate_fiscal_year, JournalLineInput, JournalService};
use super::vat_filing::{self, Period};
use super::vat_received;
use super::vat_report::{round_centimes, ACQUISITION};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn refuse(message: &str) -> AppError {
    AppError::Validation(message.into())
}

/// What the person has to know that the books do not tell.
#[derive(Default)]
pub struct Answers {
    /// The VAT return for the time of the expense has been handed in.
    pub vat_return_filed: Option<bool>,
    /// A paid expense: the bank paid the new total, Konto only recorded it wrongly.
    pub bank_paid_new_total: Option<bool>,
    /// What left the account, if the payment converted money.
    pub actual_base_amount: Option<Decimal>,
}

pub struct Entry {
    /// reversal, booking or payment
    pub kind: &'static str,
    pub date: NaiveDate,
    pub lines: Vec<JournalLineInput>,
    pub exchange_rate: Option<Decimal>,
    /// The handed-in VAT return this entry corrects.
    pub corrects: Option<Period>,
    /// Noted for that return, yet counts in the figures it is entered in.
    pub counts_now: bool,
    /// By how much the foreign account paid from changes, in its currency.
    pub foreign: Option<(String, Decimal)>,
}

#[derive(Default)]
pub struct Booking {
    pub entries: Vec<Entry>,
    /// Added to what is still to be paid: expense currency and ledger currency.
    pub open: (Decimal, Decimal),
    pub needs_vat_answer: bool,
    pub needs_bank_answer: bool,
    pub bank_matched: bool,
    /// date_year_closed, date_vat_filed
    pub warnings: Vec<&'static str>,
}

fn before_this_quarter(date: NaiveDate) -> bool {
    let today = chrono::Local::now().date_naive();
    (date.year(), (date.month0()) / 3) < (today.year(), today.month0() / 3)
}

/// The rate of a line, if the line shows in a VAT return: the net tax rate
/// method deducts no input tax, only acquisition tax is declared per purchase.
async fn counted_rate(db: &impl ConnectionTrait, id: &str) -> Result<Option<vat_rate::Model>, AppError> {
    let db_err = |e: DbErr| AppError::Database(e.to_string());
    let Some(rate) = vat_rate::Entity::find_by_id(id).one(db).await.map_err(db_err)? else { return Ok(None) };
    let flat = company_setting::Entity::find()
        .one(db)
        .await
        .map_err(db_err)?
        .is_some_and(|s| s.vat_method == "flat_rate");
    Ok((!flat || rate.vat_category == ACQUISITION).then_some(rate))
}

#[derive(Serialize)]
pub struct FiledCorrection {
    pub period_from: NaiveDate,
    pub period_to: NaiveDate,
    pub taxable_amount: Decimal,
    pub vat_amount: Decimal,
}

pub(super) async fn filed_corrections(db: &impl ConnectionTrait, booking: &Booking) -> Result<Vec<FiledCorrection>, AppError> {
    let mut found: Vec<FiledCorrection> = Vec::new();
    for entry in &booking.entries {
        let Some((period_from, period_to)) = entry.corrects.filter(|_| !entry.counts_now) else { continue };
        for line in &entry.lines {
            let Some(id) = &line.vat_rate_id else { continue };
            let Some(rate) = counted_rate(db, id).await? else { continue };
            let amount = line.debit_amount - line.credit_amount;
            let tax = round_centimes(amount * rate.rate / Decimal::ONE_HUNDRED);
            match found.iter_mut().find(|f| f.period_from == period_from) {
                Some(f) => {
                    f.taxable_amount += amount;
                    f.vat_amount += tax;
                }
                None => found.push(FiledCorrection { period_from, period_to, taxable_amount: amount, vat_amount: tax }),
            }
        }
    }
    Ok(found)
}

/// The day to book on: the wanted one, unless it is closed, locked or already declared.
async fn date_for(
    db: &impl ConnectionTrait,
    wanted: NaiveDate,
    declared: bool,
    warnings: &mut Vec<&'static str>,
) -> Result<NaiveDate, AppError> {
    let why = if declared {
        "date_vat_filed"
    } else if books_service::open_date(db, wanted).await? != wanted {
        "date_books_locked"
    } else if validate_fiscal_year(db, wanted).await.is_err() {
        "date_year_closed"
    } else {
        return Ok(wanted);
    };
    let today = chrono::Local::now().date_naive();
    validate_fiscal_year(db, today).await?;
    if !warnings.contains(&why) {
        warnings.push(why);
    }
    Ok(today)
}

/// Lines compared by account, side, amount and VAT rate.
fn shape(lines: &[JournalLineInput]) -> Vec<(String, Decimal, Option<String>)> {
    let mut shape: Vec<_> = lines.iter()
        .map(|l| (l.account_id.clone(), (l.debit_amount - l.credit_amount).round_dp(2), l.vat_rate_id.clone()))
        .collect();
    shape.sort();
    shape
}

fn input_of(line: &journal_line::Model) -> JournalLineInput {
    JournalLineInput {
        account_id: line.account_id.clone(),
        debit_amount: line.debit_amount,
        credit_amount: line.credit_amount,
        description: line.description.clone(),
        vat_rate_id: line.vat_rate_id.clone(),
    }
}

pub(super) async fn plan(
    db: &impl ConnectionTrait,
    old: &expense::Model,
    new: &expense::Model,
    answers: &Answers,
) -> Result<Booking, AppError> {
    let entry_id = old.journal_entry_id.as_deref().ok_or_else(|| {
        refuse("This expense was taken over as an open item. Book the correction in the journal.")
    })?;
    let (entry, lines) = JournalService::get_by_id(db, entry_id).await?;
    if !journal_reversal::in_effect(db, &entry).await? {
        return Err(refuse("The booking of this expense was reversed in the journal. Book the correction there."));
    }
    let booked: Vec<JournalLineInput> = lines.iter().map(input_of).collect();
    let same_rate = (old.currency_id == new.currency_id && old.expense_date == new.expense_date)
        .then_some(entry.exchange_rate);
    let (wanted, exchange_rate) = expense_booking::approval_lines(db, new, same_rate).await?;

    let mut booking = Booking::default();
    let rebook = shape(&booked) != shape(&wanted) || old.expense_date != new.expense_date;
    let mut has_vat = false;
    for id in booked.iter().chain(&wanted).filter_map(|l| l.vat_rate_id.as_deref()) {
        has_vat |= counted_rate(db, id).await?.is_some();
    }
    // The return each of the two entries belongs to, if it was handed in.
    let mut old_return = None;
    let mut new_return = None;
    if rebook && has_vat {
        old_return = match vat_filing::corrects(db, entry_id).await? {
            Some(period) => Some(period),
            None => vat_filing::covering(db, entry.date).await?,
        };
        new_return = match vat_filing::covering(db, new.expense_date).await? {
            Some(period) => Some(period),
            None => old_return.filter(|_| new.expense_date == old.expense_date),
        };
        let unsure = |known: &Option<Period>, date| known.is_none() && before_this_quarter(date);
        let asked = unsure(&old_return, entry.date) || unsure(&new_return, new.expense_date);
        booking.needs_vat_answer = asked && answers.vat_return_filed.is_none();
        if asked && answers.vat_return_filed == Some(true) {
            let guess = |date| before_this_quarter(date).then(|| vat_filing::quarter(date));
            old_return = old_return.or_else(|| guess(entry.date));
            new_return = new_return.or_else(|| guess(new.expense_date));
        }
    }
    if rebook {
        let reversal = booked.iter()
            .map(|l| JournalLineInput { debit_amount: l.credit_amount, credit_amount: l.debit_amount, ..l.clone() })
            .collect();
        let date = date_for(db, entry.date, old_return.is_some(), &mut booking.warnings).await?;
        let rate = entry.exchange_rate;
        let counts_now = vat_received::is_moved(db, entry_id).await?;
        booking.entries.push(Entry { kind: "reversal", date, lines: reversal, exchange_rate: rate, corrects: old_return, counts_now, foreign: None });
        let date = date_for(db, new.expense_date, new_return.is_some(), &mut booking.warnings).await?;
        let counts_now = vat_received::later_day(db, new).await?.is_some();
        booking.entries.push(Entry { kind: "booking", date, lines: wanted.clone(), exchange_rate, corrects: new_return, counts_now, foreign: None });
    }
    if old.status == "paid" {
        payment(db, old, new, &booked, &wanted, answers, &mut booking).await?;
    }
    Ok(booking)
}

const FOREIGN_UNKNOWN: &str = "Konto cannot tell by how much the foreign-currency account paid from changes. Book the \
                              correction of the payment in the journal.";

fn foreign_unknown() -> AppError {
    AppError::Refused { code: "foreign_account", message: FOREIGN_UNKNOWN.into() }
}

/// For an expense that is paid: what the correction means for the payment.
async fn payment(
    db: &impl ConnectionTrait,
    old: &expense::Model,
    new: &expense::Model,
    booked: &[JournalLineInput],
    wanted: &[JournalLineInput],
    answers: &Answers,
    booking: &mut Booking,
) -> Result<(), AppError> {
    let cleared = expense_booking::payable_of(db, wanted).await? - expense_booking::payable_of(db, booked).await?;
    let difference = new.total - old.total;
    if cleared.is_zero() && difference.is_zero() {
        return Ok(());
    }
    let (Some(account), Some(entry_id)) = (&old.payment_account_id, &old.payment_journal_entry_id) else {
        return Err(refuse("This expense is marked as paid without a payment in the journal. Book the correction there."));
    };
    booking.bank_matched = bank_match::Entity::find()
        .filter(bank_match::Column::Kind.eq("expense"))
        .filter(bank_match::Column::TargetId.eq(&old.id))
        .filter(bank_match::Column::PaymentId.is_null())
        .filter(bank_match::Column::UndoneAt.is_null())
        .count(db)
        .await
        .map_err(db_err)?
        > 0;
    let (entry, _) = JournalService::get_by_id(db, entry_id).await?;
    if !journal_reversal::in_effect(db, &entry).await? {
        return Err(refuse("The payment of this expense was reversed in the journal. Book the correction there."));
    }
    // With what earlier corrections and differences moved.
    let (paid, paid_foreign) = expense_foreign::paid(db, old, account).await?;
    let own = super::exchange_rate_service::ExchangeRateService::base_currency(db).await?.id;
    let account_currency = expense_booking::account_currency(db, account, &own).await?;
    let converted = account_currency != new.currency_id;

    // A matched bank line says what left the account.
    let bank_diff = if booking.bank_matched {
        converted.then_some(Decimal::ZERO)
    } else {
        booking.needs_bank_answer = answers.bank_paid_new_total.is_none();
        match answers.bank_paid_new_total {
            Some(true) if !expense_difference::open(db, &old.id).await?.0.is_zero() => {
                return Err(refuse("A difference of this expense is still open. Pay or match it first."));
            }
            Some(true) if converted => Some(answers.actual_base_amount.map_or(Decimal::ZERO, |a| a.round_dp(2) - paid)),
            Some(true) => Some(expense_booking::payable_of(db, wanted).await? - paid),
            _ => None,
        }
    };
    match bank_diff {
        Some(bank_diff) => {
            if !cleared.is_zero() || !bank_diff.is_zero() {
                let lines = expense_booking::adjustment_lines(db, account, cleared, bank_diff, "Payment correction").await?;
                // The account's own amount has to follow, where the payment noted one.
                let foreign = match paid_foreign {
                    Some(before) if account_currency == new.currency_id && old.currency_id == new.currency_id => {
                        if bank_diff.is_zero() && new.total != before {
                            return Err(foreign_unknown());
                        }
                        Some((account.clone(), before - new.total))
                    }
                    Some(_) if !bank_diff.is_zero() => return Err(foreign_unknown()),
                    _ => None,
                };
                let date = date_for(db, entry.date, false, &mut booking.warnings).await?;
                booking.entries.push(Entry { kind: "payment", date, lines, exchange_rate: None, corrects: None, counts_now: false, foreign });
            }
        }
        // The difference stays open.
        None if old.currency_id != new.currency_id => {
            return Err(refuse("The currency of a paid expense cannot be changed while the paid amount stays as it is."));
        }
        None => booking.open = (difference, cleared),
    }
    Ok(())
}
