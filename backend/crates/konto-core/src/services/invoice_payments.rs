//! Payments of invoices: booking them, and the status that follows from them.
use chrono::Utc;
use konto_common::enums::InvoiceStatus;
use konto_common::error::AppError;
use konto_db::entities::{invoice, invoice_payment};
use konto_db::repository::invoice_payment_repo::InvoicePaymentRepo;
use konto_db::repository::invoice_repo::InvoiceRepo;
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, DatabaseConnection, Set, TransactionTrait};
use uuid::Uuid;

use super::invoice_service::InvoiceService;
use super::invoice_workflow::{build_payment_journal_lines, resolve_bank_account};
use super::journal_service::JournalService;

/// A payment to book on an invoice.
pub(super) struct Payment<'a> {
    /// In the invoice's own currency.
    pub amount: Decimal,
    pub date: chrono::NaiveDate,
    pub bank_account_id: &'a str,
    /// What arrived in the ledger currency, if the payment converted money.
    pub actual_base_amount: Option<Decimal>,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub bank_transaction_id: Option<String>,
}

/// Record a partial (or full) payment on an invoice.
#[allow(clippy::too_many_arguments)]
pub async fn record_payment(
    db: &DatabaseConnection,
    invoice_id: &str,
    amount: Decimal,
    payment_date: chrono::NaiveDate,
    bank_account_id: &str,
    actual_base_amount: Option<Decimal>,
    payment_method: Option<String>,
    reference: Option<String>,
    user_id: &str,
) -> Result<invoice_payment::Model, AppError> {
    let _settling = super::settling_lock::lock_settling().await;
    let payment = Payment {
        amount, date: payment_date, bank_account_id, actual_base_amount,
        method: payment_method, reference, bank_transaction_id: None,
    };
    let txn = db.begin().await.map_err(|e| AppError::Database(e.to_string()))?;
    let booked = book_payment(&txn, invoice_id, payment, user_id).await?;
    txn.commit().await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(booked)
}

/// Books a payment and sets the invoice to partial or paid. The caller holds the
/// lock and commits.
pub(super) async fn book_payment(
    db: &impl ConnectionTrait,
    invoice_id: &str,
    payment: Payment<'_>,
    user_id: &str,
) -> Result<invoice_payment::Model, AppError> {
    let inv = InvoiceService::get_invoice_model(db, invoice_id).await?;
    if !can_be_paid(&inv) {
        return Err(AppError::Validation(
            "Only sent, overdue or partially-paid invoices can receive payments".to_string(),
        ));
    }

    let amount = payment.amount;
    if amount <= Decimal::ZERO {
        return Err(AppError::Validation("Payment amount must be positive".into()));
    }
    if amount > open_amount(db, &inv).await? {
        return Err(AppError::Validation("Payment is more than the open amount of the invoice".into()));
    }

    let bank_account = resolve_bank_account(db, payment.bank_account_id).await?;
    // `amount` is denominated in the invoice's own currency (its face value) —
    // for a base-currency invoice that's identical to the base amount, so
    // existing single-currency behavior is unchanged.
    let (journal_lines, entry_rate) =
        build_payment_journal_lines(db, &inv, &bank_account, amount, payment.actual_base_amount).await?;

    // Create journal entry for this payment
    let inv_num = inv.invoice_number.as_deref().unwrap_or(&inv.id);
    let description = format!("Payment for {inv_num}");

    let (entry, _) = JournalService::create(
        db,
        payment.date,
        &description,
        Some(format!("PAY-{inv_num}-{}", Uuid::new_v4().to_string().split('-').next().unwrap_or("x"))),
        inv.currency_id.clone(),
        entry_rate,
        Some(user_id.to_string()),
        journal_lines,
    )
    .await?;

    JournalService::post_entry(db, &entry.id).await?;

    let booked = invoice_payment::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        invoice_id: Set(invoice_id.to_string()),
        amount: Set(amount),
        payment_date: Set(payment.date),
        payment_method: Set(payment.method),
        reference: Set(payment.reference),
        bank_transaction_id: Set(payment.bank_transaction_id),
        journal_entry_id: Set(Some(entry.id)),
        created_at: Set(Utc::now().naive_utc()),
    };
    let booked = InvoicePaymentRepo::create(db, booked)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    settle(db, inv, booked.journal_entry_id.clone()).await?;
    Ok(booked)
}

/// Sets the status that follows from the payments there are now.
pub(super) async fn settle(
    db: &impl ConnectionTrait,
    inv: invoice::Model,
    last_entry: Option<String>,
) -> Result<(), AppError> {
    let paid = amount_paid(db, &inv.id).await?.round_dp(2);
    let status = if paid >= inv.total {
        InvoiceStatus::Paid
    } else if paid > Decimal::ZERO {
        InvoiceStatus::Partial
    } else if inv.due_date < chrono::Local::now().date_naive() {
        InvoiceStatus::Overdue
    } else {
        InvoiceStatus::Sent
    };
    let mut model: invoice::ActiveModel = inv.into();
    model.payment_journal_entry_id = Set(last_entry.filter(|_| status == InvoiceStatus::Paid));
    model.status = Set(status.to_string());
    model.updated_at = Set(Utc::now().naive_utc());
    InvoiceRepo::update(db, model).await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

pub(super) fn can_be_paid(inv: &invoice::Model) -> bool {
    [InvoiceStatus::Sent, InvoiceStatus::Overdue, InvoiceStatus::Partial]
        .iter()
        .any(|status| inv.status == status.as_str())
}

/// What is still to be paid, in the invoice's own currency. Drafts, paid and
/// cancelled invoices have nothing open.
pub async fn open_amount(
    db: &impl ConnectionTrait,
    inv: &invoice::Model,
) -> Result<Decimal, AppError> {
    if !can_be_paid(inv) {
        return Ok(Decimal::ZERO);
    }
    Ok((inv.total - amount_paid(db, &inv.id).await?).round_dp(2).max(Decimal::ZERO))
}

/// List payments for an invoice.
pub async fn list_payments(
    db: &DatabaseConnection,
    invoice_id: &str,
) -> Result<Vec<invoice_payment::Model>, AppError> {
    InvoicePaymentRepo::find_by_invoice(db, invoice_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))
}

/// Get the total amount paid for an invoice.
pub async fn amount_paid(
    db: &impl ConnectionTrait,
    invoice_id: &str,
) -> Result<Decimal, AppError> {
    InvoicePaymentRepo::sum_by_invoice(db, invoice_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))
}
