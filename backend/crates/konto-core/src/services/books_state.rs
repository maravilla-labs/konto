//! What stays special about a record made from the books once it exists.

use chrono::Utc;
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_db::entities::{expense, expense_book_link, expense_receipt, journal_attachment};
use konto_db::repository::expense_repo::ExpenseRepo;
use sea_orm::*;

use super::books_proposals::PaymentOption;
use super::books_scan::{db_err, Books};

async fn links(db: &impl ConnectionTrait, expense_id: &str) -> Result<Vec<expense_book_link::Model>, AppError> {
    expense_book_link::Entity::find()
        .filter(expense_book_link::Column::ExpenseId.eq(expense_id))
        .all(db)
        .await
        .map_err(db_err)
}

/// The entries that booked the purchase itself.
pub(super) async fn booking_entries(db: &impl ConnectionTrait, exp: &expense::Model) -> Result<Vec<String>, AppError> {
    let mut found: Vec<String> = exp.journal_entry_id.iter().cloned().collect();
    if exp.from_books {
        found.extend(links(db, &exp.id).await?.into_iter().filter(|l| l.role == "vat").map(|l| l.journal_entry_id));
    }
    Ok(found)
}

/// A payment Konto booked for the record is Konto's: it does not just go away.
async fn let_go(db: &impl ConnectionTrait, exp: &expense::Model) -> Result<(), AppError> {
    if let Some(paid) = &exp.payment_journal_entry_id
        && exp.journal_entry_id.as_ref() != Some(paid)
        && !links(db, &exp.id).await?.iter().any(|l| &l.journal_entry_id == paid)
    {
        return Err(AppError::Validation(
            "Konto booked the payment of this expense. Undo the bank match first, or reverse the payment in the journal".into(),
        ));
    }
    // Receipts are part of the books and stay with the booking.
    if let Some(entry_id) = &exp.journal_entry_id {
        let receipts = expense_receipt::Entity::find()
            .filter(expense_receipt::Column::ExpenseId.eq(&exp.id))
            .all(db)
            .await
            .map_err(db_err)?;
        for receipt in receipts {
            journal_attachment::ActiveModel {
                id: Set(receipt.id.clone()),
                journal_entry_id: Set(entry_id.clone()),
                file_name: Set(receipt.file_name),
                storage_key: Set(receipt.storage_key),
                file_size: Set(receipt.file_size),
                mime_type: Set(receipt.mime_type),
                uploaded_by: Set(None),
                created_at: Set(receipt.uploaded_at),
            }
            .insert(db)
            .await
            .map_err(db_err)?;
            expense_receipt::Entity::delete_by_id(receipt.id).exec(db).await.map_err(db_err)?;
        }
    }
    expense_book_link::Entity::delete_many()
        .filter(expense_book_link::Column::ExpenseId.eq(&exp.id))
        .exec(db)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The caller holds the settling lock.
pub(super) async fn cancel(db: &DatabaseConnection, exp: expense::Model) -> Result<expense::Model, AppError> {
    if exp.status == ExpenseStatus::Cancelled.as_str() {
        return Err(AppError::Validation("This expense is cancelled already".into()));
    }
    let txn = db.begin().await.map_err(db_err)?;
    let_go(&txn, &exp).await?;
    let mut model: expense::ActiveModel = exp.into();
    model.status = Set(ExpenseStatus::Cancelled.to_string());
    model.journal_entry_id = Set(None);
    model.payment_journal_entry_id = Set(None);
    model.payment_account_id = Set(None);
    model.updated_at = Set(Utc::now().naive_utc());
    let saved = ExpenseRepo::update(&txn, model).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)?;
    Ok(saved)
}

/// The caller holds the settling lock.
pub(super) async fn delete(db: &DatabaseConnection, exp: &expense::Model) -> Result<(), AppError> {
    let txn = db.begin().await.map_err(db_err)?;
    let_go(&txn, exp).await?;
    ExpenseRepo::delete(&txn, &exp.id).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)
}

/// Bookings that may have paid an open record.
pub async fn payment_options(db: &impl ConnectionTrait, exp: &expense::Model) -> Result<Vec<PaymentOption>, AppError> {
    if !exp.from_books || exp.status != ExpenseStatus::Approved.as_str() {
        return Ok(Vec::new());
    }
    let books = Books::load(db).await?;
    let entries = booking_entries(db, exp).await?;
    let lines = konto_db::entities::journal_line::Entity::find()
        .filter(konto_db::entities::journal_line::Column::JournalEntryId.is_in(entries))
        .all(db)
        .await
        .map_err(db_err)?;
    let owed = lines.iter().filter(|l| books.is_payables(l)).map(|l| l.credit_amount - l.debit_amount).sum();
    let Some(entry_id) = &exp.journal_entry_id else { return Ok(Vec::new()) };
    let Some(purchase) = konto_db::entities::journal_entry::Entity::find_by_id(entry_id).one(db).await.map_err(db_err)? else {
        return Ok(Vec::new());
    };
    Ok(super::books_match::payments(&books, &purchase, owed, None))
}

/// A payment that came into the books after the record was made, by an import or
/// by hand, must not be booked a second time.
pub(super) async fn refuse_if_paid_in_books(db: &impl ConnectionTrait, exp: &expense::Model) -> Result<(), AppError> {
    for option in payment_options(db, exp).await? {
        let entry = konto_db::entities::journal_entry::Entity::find_by_id(&option.entry_id).one(db).await.map_err(db_err)?;
        if entry.is_some_and(|e| e.created_at > exp.created_at) {
            return Err(AppError::Refused {
                code: "paid_in_books",
                message: format!(
                    "The books already have a payment of this amount ({} {}). Link it to the expense instead of booking \
                     another one",
                    option.date, option.description
                ),
            });
        }
    }
    Ok(())
}

/// The booking that paid an open record is in the books: link it, book nothing.
pub async fn link_payment(db: &DatabaseConnection, id: &str, entry_id: &str) -> Result<expense::Model, AppError> {
    let _matching = super::settling_lock::lock_matching().await;
    let _settling = super::settling_lock::lock_settling().await;
    let txn = db.begin().await.map_err(db_err)?;
    let exp = super::expense_service::ExpenseService::get_expense_model(&txn, id).await?;
    super::journal_reversal::ensure_booked(&txn, exp.journal_entry_id.as_deref()).await?;
    let option = payment_options(&txn, &exp).await?.into_iter().find(|o| o.entry_id == entry_id).ok_or_else(|| {
        AppError::Validation("That booking does not pay this expense, or another record has it".into())
    })?;
    expense_book_link::ActiveModel {
        journal_entry_id: Set(option.entry_id.clone()),
        expense_id: Set(exp.id.clone()),
        role: Set("payment".into()),
    }
    .insert(&txn)
    .await
    .map_err(db_err)?;
    let mut model: expense::ActiveModel = exp.into();
    model.status = Set(ExpenseStatus::Paid.to_string());
    model.payment_journal_entry_id = Set(Some(option.entry_id));
    model.payment_account_id = Set(option.account_id);
    model.updated_at = Set(Utc::now().naive_utc());
    let saved = ExpenseRepo::update(&txn, model).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)?;
    Ok(saved)
}

/// An entry that an expense record stands for stays until the record lets it go.
pub(super) async fn refuse_if_recorded(db: &impl ConnectionTrait, entry_id: &str) -> Result<(), AppError> {
    let Some(link) = expense_book_link::Entity::find_by_id(entry_id).one(db).await.map_err(db_err)? else {
        return Ok(());
    };
    let exp = ExpenseRepo::find_by_id(db, &link.expense_id).await.map_err(db_err)?;
    Err(AppError::Refused {
        code: "entry_has_expense_record",
        message: format!(
            "Expense {} was made from this booking. Delete that record first; that books nothing",
            exp.and_then(|e| e.expense_number).unwrap_or_default()
        ),
    })
}
