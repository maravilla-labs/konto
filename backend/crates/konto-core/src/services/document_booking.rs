//! A booking a document stands on is not reversed by hand: the document would
//! stay open or paid. The booking of a payment is the one exception, because no
//! other step takes a manual payment back: its document opens again with it.

use chrono::Utc;
use konto_common::enums::{CreditNoteStatus, ExpenseStatus, InvoiceStatus};
use konto_common::error::AppError;
use konto_db::entities::{
    credit_note, expense, expense_correction, invoice, invoice_payment, journal_entry, payroll_correction,
    payroll_run, thirteenth_accrual,
};
use konto_db::repository::expense_repo::ExpenseRepo;
use konto_db::repository::journal_repo::JournalRepo;
use sea_orm::*;

use super::invoice_service::InvoiceService;
use super::invoice_workflow::OPEN_ITEM_REFERENCE;
use super::journal_service::JournalService;
use super::{expense_difference, invoice_payments, journal_reversal};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn refuse(code: &'static str, message: String) -> AppError {
    AppError::Refused { code, message }
}

/// Refuses the booking of a document. For the booking of a payment, takes the
/// payment back from its document; the caller then reverses the entry. The
/// caller holds the settling lock.
pub(super) async fn release(
    db: &(impl ConnectionTrait + TransactionTrait),
    entry_id: &str,
    user_id: &str,
) -> Result<(), AppError> {
    let Some(entry) = JournalRepo::find_entry_by_id(db, entry_id).await.map_err(db_err)? else {
        return Ok(());
    };
    // A draft or an entry taken back already: the reversal itself answers.
    if !journal_reversal::in_effect(db, &entry).await? {
        return Ok(());
    }
    refuse_document(db, &entry).await?;
    take_back_invoice_payment(db, entry_id).await?;
    take_back_expense_payment(db, entry_id, user_id).await
}

async fn refuse_document(db: &impl ConnectionTrait, entry: &journal_entry::Model) -> Result<(), AppError> {
    let id = entry.id.as_str();
    let booked = invoice::Entity::find()
        .filter(invoice::Column::JournalEntryId.eq(id))
        .filter(invoice::Column::Status.is_not_in([InvoiceStatus::Draft.as_str(), InvoiceStatus::Cancelled.as_str()]))
        .one(db)
        .await
        .map_err(db_err)?;
    if let Some(inv) = booked {
        let number = inv.invoice_number.unwrap_or_default();
        if entry.reference.as_deref().unwrap_or_default().starts_with(OPEN_ITEM_REFERENCE) {
            return Err(refuse(
                "entry_of_open_item",
                format!("Invoice {number} was taken over as an open item and stands on this booking. Book a correction \
                         as a new entry"),
            ));
        }
        return Err(refuse(
            "entry_of_invoice",
            format!("This booking belongs to invoice {number}. Cancel the invoice instead. If it has a payment, \
                     reverse the booking of the payment or undo the bank match first"),
        ));
    }
    let note = credit_note::Entity::find()
        .filter(credit_note::Column::JournalEntryId.eq(id))
        .filter(credit_note::Column::Status.ne(CreditNoteStatus::Cancelled.as_str()))
        .one(db)
        .await
        .map_err(db_err)?;
    if let Some(note) = note {
        let number = note.credit_note_number.unwrap_or_default();
        return Err(refuse(
            "entry_of_credit_note",
            format!("This booking belongs to credit note {number}. Cancel the credit note instead"),
        ));
    }
    let bought = expense::Entity::find()
        .filter(expense::Column::JournalEntryId.eq(id))
        .filter(expense::Column::Status.ne(ExpenseStatus::Cancelled.as_str()))
        .count(db)
        .await
        .map_err(db_err)?;
    let corrected = expense_correction::Entity::find()
        .filter(expense_correction::Column::JournalEntryId.eq(id))
        .filter(expense_correction::Column::Kind.eq("corrected"))
        .count(db)
        .await
        .map_err(db_err)?;
    if bought + corrected > 0 {
        return Err(refuse(
            "entry_of_expense",
            "This booking belongs to an expense. Correct or cancel the expense instead. If it is paid, reverse the \
             booking of the payment or undo the bank match first"
                .into(),
        ));
    }
    let salaries = payroll_run::Entity::find()
        .filter(payroll_run::Column::JournalEntryId.eq(id))
        .count(db)
        .await
        .map_err(db_err)?;
    let settled = payroll_correction::Entity::find()
        .filter(payroll_correction::Column::JournalEntryId.eq(id))
        .count(db)
        .await
        .map_err(db_err)?;
    let accrued = thirteenth_accrual::Entity::find()
        .filter(thirteenth_accrual::Column::JournalEntryId.eq(id))
        .filter(thirteenth_accrual::Column::PayrollRunId.is_not_null())
        .count(db)
        .await
        .map_err(db_err)?;
    if salaries + settled + accrued > 0 {
        return Err(refuse(
            "entry_of_payroll",
            "This booking belongs to a payroll run. Correct the month with a payroll correction instead".into(),
        ));
    }
    Ok(())
}

async fn take_back_invoice_payment(db: &impl ConnectionTrait, entry_id: &str) -> Result<(), AppError> {
    let payments = invoice_payment::Entity::find()
        .filter(invoice_payment::Column::JournalEntryId.eq(entry_id))
        .all(db)
        .await
        .map_err(db_err)?;
    // Marked as paid leaves no payment row, only the entry on the invoice.
    let mut invoices: Vec<String> = invoice::Entity::find()
        .filter(invoice::Column::PaymentJournalEntryId.eq(entry_id))
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .map(|i| i.id)
        .collect();
    for payment in payments {
        invoice_payment::Entity::delete_by_id(payment.id).exec(db).await.map_err(db_err)?;
        // A fee alone never changed the invoice.
        if !payment.amount.is_zero() {
            invoices.push(payment.invoice_id);
        }
    }
    invoices.sort();
    invoices.dedup();
    for id in invoices {
        let inv = InvoiceService::get_invoice_model(db, &id).await?;
        if inv.status != InvoiceStatus::Cancelled.as_str() {
            invoice_payments::settle(db, inv, None).await?;
        }
    }
    Ok(())
}

async fn take_back_expense_payment(
    db: &(impl ConnectionTrait + TransactionTrait),
    entry_id: &str,
    user_id: &str,
) -> Result<(), AppError> {
    // The payment of a difference after a correction: the difference is open again.
    expense_correction::Entity::delete_many()
        .filter(expense_correction::Column::JournalEntryId.eq(entry_id))
        .filter(expense_correction::Column::Kind.eq("settled"))
        .exec(db)
        .await
        .map_err(db_err)?;
    let paid = expense::Entity::find()
        .filter(expense::Column::PaymentJournalEntryId.eq(entry_id))
        .all(db)
        .await
        .map_err(db_err)?;
    for exp in paid {
        let added = expense_difference::take_back_payment(db, &exp.id).await?;
        let mut model: expense::ActiveModel = exp.into();
        model.status = Set(ExpenseStatus::Approved.to_string());
        model.payment_account_id = Set(None);
        model.payment_journal_entry_id = Set(None);
        model.updated_at = Set(Utc::now().naive_utc());
        ExpenseRepo::update(db, model).await.map_err(db_err)?;
        for id in added {
            let (entry, _) = JournalService::get_by_id(db, &id).await?;
            if journal_reversal::in_effect(db, &entry).await? {
                JournalService::reverse_entry(db, &id, user_id).await?;
            }
        }
    }
    Ok(())
}
