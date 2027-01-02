use chrono::Utc;
use konto_common::error::AppError;
use konto_common::enums::CreditNoteStatus;
use konto_db::entities::{account, credit_note, invoice};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::credit_note_repo::CreditNoteRepo;
use rust_decimal::Decimal;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use super::credit_note_service::CreditNoteService;
use super::document_rate::{self, Rate};
use super::invoice_service::InvoiceService;
use super::invoice_workflow::original_invoice_exchange_rate;
use super::journal_service::JournalService;
use super::sales_booking::{self, Direction, SalesLine};

/// Transition draft → issued: assign GS number and create reversing journal entry.
pub async fn issue(
    db: &DatabaseConnection,
    id: &str,
    given: Option<Decimal>,
    user_id: &str,
) -> Result<(credit_note::Model, Option<Rate>), AppError> {
    // Before the numbering lock: this may ask for the official rate.
    let draft = CreditNoteService::get_model(db, id).await?;
    let booked = match draft.status == CreditNoteStatus::Draft.as_str() {
        true => exchange_rate(db, &draft, given).await?,
        false => None,
    };
    let numbering = super::numbering_lock::lock_numbering().await;
    let cn = CreditNoteService::get_model(db, id).await?;
    if cn.status != CreditNoteStatus::Draft.as_str() {
        return Err(AppError::Validation(
            "Only draft credit notes can be issued".into(),
        ));
    }
    if (&cn.currency_id, cn.issue_date, &cn.invoice_id) != (&draft.currency_id, draft.issue_date, &draft.invoice_id) {
        return Err(AppError::Conflict("The credit note was changed meanwhile. Check it and issue it again".into()));
    }

    let lines = CreditNoteRepo::find_lines_by_credit_note(db, id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    let year = cn.issue_date.format("%Y").to_string().parse::<i32>().unwrap_or(2026);
    let cn_number = CreditNoteRepo::next_credit_note_number(db, year)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    // The receivable against revenue and VAT, the reverse of the invoice.
    let receivable = find_account_by_number(db, 1100).await?;
    let vat_liability = find_account_by_number(db, 2200).await?;
    let rate = booked.as_ref().map(|r| r.rate);
    let lines = lines
        .into_iter()
        .map(|l| SalesLine {
            account_id: l.account_id,
            net: l.line_total,
            description: l.description,
            vat_rate_id: l.vat_rate_id,
        })
        .collect();
    let journal_lines = sales_booking::journal_lines(
        Direction::CreditNote, &receivable.id, &vat_liability.id, lines, cn.vat_amount, rate,
    );

    let description = format!("Credit Note {cn_number}");
    let (entry, _) = JournalService::create(
        db,
        cn.issue_date,
        &description,
        Some(cn_number.clone()),
        cn.currency_id.clone(),
        rate,
        Some(user_id.to_string()),
        journal_lines,
    )
    .await?;

    JournalService::post_entry(db, &entry.id).await?;

    let now = Utc::now().naive_utc();
    let mut model: credit_note::ActiveModel = cn.into();
    model.status = Set(CreditNoteStatus::Issued.to_string());
        tracing::info!(credit_note_id = %id, action = "issued", "Credit note issued");
    model.credit_note_number = Set(Some(cn_number));
    model.journal_entry_id = Set(Some(entry.id));
    model.updated_at = Set(now);

    let saved = CreditNoteRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    // Settling comes before numbering in the order of the locks.
    drop(numbering);
    settle_invoice(db, saved.invoice_id.as_deref()).await?;
    Ok((saved, booked))
}

/// The invoice's status follows what its credit notes now cover.
pub async fn settle_invoice(db: &DatabaseConnection, invoice_id: Option<&str>) -> Result<(), AppError> {
    let Some(id) = invoice_id else { return Ok(()) };
    let _settling = super::settling_lock::lock_settling().await;
    let inv = InvoiceService::get_invoice_model(db, id).await?;
    if matches!(inv.status.as_str(), "sent" | "overdue" | "partial" | "credited") {
        let entry = inv.payment_journal_entry_id.clone();
        super::invoice_payments::settle(db, inv, entry).await?;
    }
    Ok(())
}

/// Transition issued → applied.
pub async fn apply(
    db: &DatabaseConnection,
    id: &str,
) -> Result<credit_note::Model, AppError> {
    let cn = CreditNoteService::get_model(db, id).await?;
    if cn.status != CreditNoteStatus::Issued.as_str() {
        return Err(AppError::Validation(
            "Only issued credit notes can be applied".into(),
        ));
    }

    let now = Utc::now().naive_utc();
    let mut model: credit_note::ActiveModel = cn.into();
    model.status = Set(CreditNoteStatus::Applied.to_string());
        tracing::info!(credit_note_id = %id, action = "applied", "Credit note applied");
    model.updated_at = Set(now);

    CreditNoteRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))
}

/// Cancel a credit note. Reverse journal entry if one was created.
pub async fn cancel(
    db: &DatabaseConnection,
    id: &str,
    user_id: &str,
) -> Result<credit_note::Model, AppError> {
    let settling = super::settling_lock::lock_settling().await;
    let cn = CreditNoteService::get_model(db, id).await?;
    if cn.status != CreditNoteStatus::Issued.as_str() && cn.status != CreditNoteStatus::Draft.as_str() {
        return Err(AppError::Validation(
            "Only draft or issued credit notes can be cancelled".into(),
        ));
    }

    if let Some(ref je_id) = cn.journal_entry_id {
        JournalService::reverse_entry(db, je_id, user_id).await?;
    }

    let now = Utc::now().naive_utc();
    let mut model: credit_note::ActiveModel = cn.into();
    model.status = Set(CreditNoteStatus::Cancelled.to_string());
        tracing::info!(credit_note_id = %id, action = "cancelled", "Credit note cancelled");
    model.updated_at = Set(now);

    let saved = CreditNoteRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    drop(settling);
    settle_invoice(db, saved.invoice_id.as_deref()).await?;
    Ok(saved)
}

/// Unpaid invoices that credit notes already cover in part or in full, as after
/// an update: with what they still have open.
pub async fn affected_invoices(
    db: &DatabaseConnection,
) -> Result<Vec<(invoice::Model, super::invoice_balance::Balance)>, AppError> {
    let unpaid = invoice::Entity::find()
        .filter(invoice::Column::Status.is_in(["sent", "overdue", "partial"]))
        .all(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut found = Vec::new();
    for inv in unpaid {
        let state = super::invoice_balance::balance(db, &inv).await?;
        if !state.credited.is_zero() {
            found.push((inv, state));
        }
    }
    Ok(found)
}

/// The rate of the invoice it corrects, so that both cancel out, else the rate of
/// its own date.
async fn exchange_rate(
    db: &DatabaseConnection,
    cn: &credit_note::Model,
    given: Option<Decimal>,
) -> Result<Option<Rate>, AppError> {
    if let Some(invoice_id) = &cn.invoice_id {
        let invoice = InvoiceService::get_invoice_model(db, invoice_id).await?;
        if invoice.currency_id == cn.currency_id && invoice.journal_entry_id.is_some() {
            let rate = original_invoice_exchange_rate(db, &invoice).await?;
            let source = "invoice".to_string();
            return Ok(rate.map(|rate| Rate { rate, date: invoice.issue_date, source }));
        }
    }
    document_rate::resolve(db, cn.currency_id.as_deref(), cn.issue_date, given).await
}

async fn find_account_by_number(
    db: &DatabaseConnection,
    number: i32,
) -> Result<account::Model, AppError> {
    AccountRepo::find_by_number(db, number)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound(format!("Account {number} not found")))
}
