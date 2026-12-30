//! The entries of a correction: what was booked for approval is taken back and
//! booked again, and the payment is put right if need be. Nothing is changed or
//! deleted in the journal.

use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{bank_match, expense, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;

use super::expense_booking;
use super::expense_difference;
use super::journal_service::{validate_fiscal_year, JournalLineInput, JournalService};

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

/// The day to book on: the wanted one, unless it is closed or already declared.
async fn date_for(
    db: &impl ConnectionTrait,
    wanted: NaiveDate,
    filed: bool,
    warnings: &mut Vec<&'static str>,
) -> Result<NaiveDate, AppError> {
    let why = if filed && before_this_quarter(wanted) {
        "date_vat_filed"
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
    if entry.status != "posted" {
        return Err(refuse("The booking of this expense was reversed in the journal. Book the correction there."));
    }
    let booked: Vec<JournalLineInput> = lines.iter().map(input_of).collect();
    let same_rate = (old.currency_id == new.currency_id && old.expense_date == new.expense_date)
        .then_some(entry.exchange_rate);
    let (wanted, exchange_rate) = expense_booking::approval_lines(db, new, same_rate).await?;

    let mut booking = Booking::default();
    let rebook = shape(&booked) != shape(&wanted) || old.expense_date != new.expense_date;
    let has_vat = booked.iter().chain(&wanted).any(|l| l.vat_rate_id.is_some());
    booking.needs_vat_answer = rebook && has_vat && answers.vat_return_filed.is_none()
        && (before_this_quarter(entry.date) || before_this_quarter(new.expense_date));
    let filed = has_vat && answers.vat_return_filed == Some(true);
    if rebook {
        let reversal = booked.iter()
            .map(|l| JournalLineInput { debit_amount: l.credit_amount, credit_amount: l.debit_amount, ..l.clone() })
            .collect();
        let date = date_for(db, entry.date, filed, &mut booking.warnings).await?;
        booking.entries.push(Entry { kind: "reversal", date, lines: reversal, exchange_rate: entry.exchange_rate });
        let date = date_for(db, new.expense_date, filed, &mut booking.warnings).await?;
        booking.entries.push(Entry { kind: "booking", date, lines: wanted.clone(), exchange_rate });
    }
    if old.status == "paid" {
        payment(db, old, new, &booked, &wanted, answers, &mut booking).await?;
    }
    Ok(booking)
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
    let (entry, lines) = JournalService::get_by_id(db, entry_id).await?;
    let paid: Decimal = lines.iter().filter(|l| &l.account_id == account).map(|l| l.credit_amount - l.debit_amount).sum();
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
                let date = date_for(db, entry.date, false, &mut booking.warnings).await?;
                booking.entries.push(Entry { kind: "payment", date, lines, exchange_rate: None });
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
