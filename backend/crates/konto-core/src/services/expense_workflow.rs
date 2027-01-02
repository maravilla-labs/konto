use super::books_service;
use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_common::enums::ExpenseStatus;
use konto_db::entities::expense;
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::expense_repo::ExpenseRepo;
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, DatabaseConnection, Set, TransactionTrait};

use super::document_rate::{self, Rate};
use super::expense_booking;
use super::expense_foreign;
use super::expense_payee::{find_payee, iban_to_pay, iban_unconfirmed};
use super::expense_service::ExpenseService;
use super::iban::normalize_iban;
use super::journal_service::JournalService;

/// Transition pending → approved: create journal entry (debit expense, credit Kreditoren).
/// `seen_iban` is the IBAN the approver was shown; approving confirms it.
pub async fn approve_expense(
    db: &DatabaseConnection,
    id: &str,
    seen_iban: Option<&str>,
    given: Option<Decimal>,
    user_id: &str,
) -> Result<(expense::Model, Option<Rate>), AppError> {
    // Before the lock: this may ask for the official rate.
    let pending = ExpenseService::get_expense_model(db, id).await?;
    let rate = match pending.status == ExpenseStatus::Pending.as_str() {
        true => document_rate::resolve(db, Some(&pending.currency_id), pending.expense_date, given).await?,
        false => None,
    };
    // Until the status is written, so nothing is booked twice.
    let _settling = super::settling_lock::lock_settling().await;
    let exp = ExpenseService::get_expense_model(db, id).await?;
    if exp.status != ExpenseStatus::Pending.as_str() {
        return Err(AppError::Validation(
            "Only pending expenses can be approved".into(),
        ));
    }
    if (&exp.currency_id, exp.expense_date) != (&pending.currency_id, pending.expense_date) {
        return Err(AppError::Conflict("The expense was changed meanwhile. Check it and approve it again".into()));
    }

    let approved_iban = iban_to_pay(&exp, find_payee(db, &exp).await?.as_ref());
    let seen_iban = seen_iban.map(normalize_iban).filter(|iban| !iban.is_empty());
    if approved_iban != seen_iban {
        return Err(AppError::Conflict(
            "The IBAN to pay is not the one shown. Check it and approve again".into(),
        ));
    }

    // Build journal lines
    let (journal_lines, exchange_rate) = expense_booking::approval_lines(db, &exp, Some(rate.as_ref().map(|r| r.rate))).await?;
    let exp_num = exp.expense_number.as_deref().unwrap_or(&exp.id);
    let description = format!("Expense {exp_num}");

    // A receipt that arrives after its period was locked is booked in the next open one.
    let booking_date = books_service::open_date(db, exp.expense_date).await?;
    let (entry, _) = JournalService::create(
        db,
        booking_date,
        &description,
        Some(exp_num.to_string()),
        Some(exp.currency_id.clone()),
        exchange_rate,
        Some(user_id.to_string()),
        journal_lines,
    )
    .await?;

    JournalService::post_entry(db, &entry.id).await?;
    super::vat_received::apply(db, &exp, &entry.id).await?;

    let now = Utc::now().naive_utc();
    let mut model: expense::ActiveModel = exp.into();
    model.status = Set(ExpenseStatus::Approved.to_string());
        tracing::info!(expense_id = %id, action = "approved", "Expense approved");
    model.journal_entry_id = Set(Some(entry.id));
    model.approved_iban = Set(approved_iban);
    model.updated_at = Set(now);

    let saved = ExpenseRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok((saved, rate))
}

/// Transition approved → paid: create payment journal entry (debit Kreditoren, credit bank).
pub async fn pay_expense(
    db: &DatabaseConnection,
    id: &str,
    payment_account_id: &str,
    payment_date: NaiveDate,
    actual_base_amount: Option<Decimal>,
    user_id: &str,
) -> Result<expense::Model, AppError> {
    // Until the status is written, so nothing is booked twice.
    let _settling = super::settling_lock::lock_settling().await;
    let txn = db.begin().await.map_err(|e| AppError::Database(e.to_string()))?;
    let paid = book_payment(&txn, id, payment_account_id, payment_date, actual_base_amount, None, user_id).await?;
    txn.commit().await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(paid)
}

/// Books the payment of an approved expense. The caller holds the lock and commits.
pub(super) async fn book_payment(
    db: &impl ConnectionTrait,
    id: &str,
    payment_account_id: &str,
    payment_date: NaiveDate,
    actual_base_amount: Option<Decimal>,
    // What a bank statement shows in the account's currency.
    seen: Option<Decimal>,
    user_id: &str,
) -> Result<expense::Model, AppError> {
    let exp = ExpenseService::get_expense_model(db, id).await?;
    // Before anything is booked, also the difference a correction left open.
    let pay_to = iban_to_pay(&exp, find_payee(db, &exp).await?.as_ref());
    if iban_unconfirmed(&exp, pay_to.as_deref()) {
        return Err(AppError::Refused {
            code: "einvoice_iban",
            message: "Confirm the IBAN of the received invoice first, on the expense.".into(),
        });
    }
    if exp.status == ExpenseStatus::Paid.as_str() {
        // Only the difference a correction left open.
        super::expense_difference::settle(db, &exp, payment_account_id, payment_date, actual_base_amount, seen, user_id).await?;
        return Ok(exp);
    }
    if exp.status != ExpenseStatus::Approved.as_str() {
        return Err(AppError::Validation(
            "Only approved expenses can be paid".into(),
        ));
    }

    if exp.from_books {
        super::books_state::refuse_if_paid_in_books(db, &exp).await?;
    }

    // Verify payment account exists
    AccountRepo::find_by_id(db, payment_account_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound("Payment account not found".into()))?;

    let journal_lines =
        expense_booking::payment_lines(db, &exp, payment_account_id, actual_base_amount).await?;

    let exp_num = exp.expense_number.as_deref().unwrap_or(&exp.id);
    let description = format!("Payment for {exp_num}");

    let (entry, lines) = JournalService::create(
        db,
        payment_date,
        &description,
        Some(format!("PAY-{exp_num}")),
        Some(exp.currency_id.clone()),
        None,
        Some(user_id.to_string()),
        journal_lines,
    )
    .await?;

    if let Some(amount) = expense_foreign::leaving(db, &exp, payment_account_id, exp.total, seen).await? {
        expense_foreign::note(db, &lines, payment_account_id, -amount).await?;
    }
    JournalService::post_entry(db, &entry.id).await?;

    let now = Utc::now().naive_utc();
    let mut model: expense::ActiveModel = exp.into();
    model.status = Set(ExpenseStatus::Paid.to_string());
        tracing::info!(expense_id = %id, action = "paid", "Expense paid");
    model.payment_account_id = Set(Some(payment_account_id.to_string()));
    model.payment_journal_entry_id = Set(Some(entry.id));
    model.updated_at = Set(now);

    ExpenseRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))
}

/// Cancel an approved or pending expense by reversing the journal entry if present.
pub async fn cancel_expense(
    db: &DatabaseConnection,
    id: &str,
    user_id: &str,
) -> Result<expense::Model, AppError> {
    // Until the status is written, so nothing is booked twice.
    let _settling = super::settling_lock::lock_settling().await;
    let exp = ExpenseService::get_expense_model(db, id).await?;
    if !exp.from_books && exp.status != ExpenseStatus::Pending.as_str() && exp.status != "approved" {
        return Err(AppError::Validation(
            "Only pending or approved expenses can be cancelled. If this one was paid with a bank \
             transaction, undo the match first."
                .into(),
        ));
    }

    // Nothing was booked for it here: it only lets go of the bookings.
    if exp.from_books {
        return super::books_state::cancel(db, exp).await;
    }

    // Approved without an entry: an imported open item whose expense was booked
    // in the old system. Cancelling would silently leave the amount in 2000.
    if exp.status == ExpenseStatus::Approved.as_str() && exp.journal_entry_id.is_none() {
        return Err(AppError::Validation(
            "This expense was taken over as an open item. Book the correction in the journal."
                .into(),
        ));
    }

    // Reverse the approval journal entry if present
    if let Some(ref je_id) = exp.journal_entry_id {
        JournalService::reverse_entry(db, je_id, user_id).await?;
    }

    let now = Utc::now().naive_utc();
    let mut model: expense::ActiveModel = exp.into();
    model.status = Set(ExpenseStatus::Cancelled.to_string());
        tracing::info!(expense_id = %id, action = "cancelled", "Expense cancelled");
    model.updated_at = Set(now);

    ExpenseRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))
}
