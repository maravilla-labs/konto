use chrono::{NaiveDate, Utc};
use konto_common::enums::{ExpenseStatus, InvoiceStatus};
use konto_common::error::AppError;
use konto_db::entities::{expense, invoice, invoice_line};
use rust_decimal::Decimal;
use sea_orm::*;
use uuid::Uuid;

use super::journal_lookup::FiscalYears;
use super::outcome::ImportOutcome;
use crate::services::invoice_workflow::OPEN_ITEM_REFERENCE;
use crate::services::journal_service::{JournalLineInput, JournalService};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub(super) struct Item {
    pub(super) customer: bool,
    pub(super) number: String,
    pub(super) contact_id: String,
    pub(super) date: NaiveDate,
    pub(super) due: NaiveDate,
    pub(super) open: Decimal,
    /// Code, id and rate; `None` in the ledger currency.
    pub(super) foreign: Option<(String, String, Decimal)>,
    pub(super) description: String,
}

impl Item {
    pub(super) fn base(&self) -> Decimal {
        self.foreign.as_ref().map_or(self.open, |f| (self.open * f.2).round_dp(2))
    }
}

pub(super) async fn add_customer_item(
    db: &DatabaseConnection,
    item: &Item,
    start: NaiveDate,
    receivable: &str,
    ledger_currency_id: &str,
    out: &mut ImportOutcome,
) -> Result<bool, AppError> {
    let existing = invoice::Entity::find()
        .filter(invoice::Column::InvoiceNumber.eq(&item.number))
        .one(db)
        .await
        .map_err(db_err)?;
    if let Some(inv) = existing {
        return same_document(inv.contact_id == item.contact_id && inv.total == item.open);
    }

    // Payments clear a foreign receivable at the rate of the linked entry. The
    // entry books the receivables against themselves, which leaves the balance as it is.
    let mut journal_entry_id = None;
    if let Some((_, currency_id, rate)) = &item.foreign {
        FiscalYears::load(db).await?.ensure(db, start, out).await?;
        let line = |debit_amount, credit_amount| JournalLineInput {
            account_id: receivable.to_string(),
            debit_amount,
            credit_amount,
            description: None,
            vat_rate_id: None,
        };
        let lines = vec![line(item.base(), Decimal::ZERO), line(Decimal::ZERO, item.base())];
        let (entry, _) = JournalService::create(
            db,
            start,
            &item.description,
            Some(format!("{OPEN_ITEM_REFERENCE}{}", item.number)),
            Some(currency_id.clone()),
            Some(*rate),
            None,
            lines,
        )
        .await?;
        JournalService::post_entry(db, &entry.id).await?;
        journal_entry_id = Some(entry.id);
    }

    let now = Utc::now().naive_utc();
    let currency_id = item.foreign.as_ref().map_or(ledger_currency_id, |f| f.1.as_str());
    let id = Uuid::new_v4().to_string();
    let inv = invoice::ActiveModel {
        id: Set(id.clone()),
        invoice_number: Set(Some(item.number.clone())),
        contact_id: Set(item.contact_id.clone()),
        project_id: Set(None),
        status: Set(InvoiceStatus::Sent.to_string()),
        issue_date: Set(item.date),
        due_date: Set(item.due),
        language: Set(None),
        currency_id: Set(Some(currency_id.to_string())),
        subtotal: Set(item.open),
        vat_amount: Set(Decimal::ZERO),
        total: Set(item.open),
        notes: Set(None),
        payment_terms: Set(None),
        journal_entry_id: Set(journal_entry_id),
        payment_journal_entry_id: Set(None),
        created_by: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        template_id: Set(None),
        content_json: Set(None),
        header_text: Set(None),
        footer_text: Set(None),
        contact_person_id: Set(None),
        bank_account_id: Set(None),
        service_date: Set(None),
        service_date_end: Set(None),
    };
    let line = invoice_line::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        invoice_id: Set(id),
        position: Set(1),
        description: Set(item.description.clone()),
        quantity: Set(Decimal::ONE),
        unit_price: Set(item.open),
        vat_rate_id: Set(None),
        vat_amount: Set(Decimal::ZERO),
        line_total: Set(item.open),
        account_id: Set(receivable.to_string()),
        discount_percent: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    };
    inv.insert(db).await.map_err(db_err)?;
    line.insert(db).await.map_err(db_err)?;
    Ok(true)
}

/// Supplier items are kept in the ledger currency and without a journal entry:
/// the payment then clears the payables at `total`.
pub(super) async fn add_supplier_item(
    db: &DatabaseConnection,
    item: &Item,
    ledger_currency_id: &str,
) -> Result<bool, AppError> {
    let existing = expense::Entity::find()
        .filter(expense::Column::ExpenseNumber.eq(&item.number))
        .one(db)
        .await
        .map_err(db_err)?;
    if let Some(exp) = existing {
        let same = exp.contact_id.as_ref() == Some(&item.contact_id) && exp.total == item.base();
        return same_document(same);
    }
    let description = match &item.foreign {
        Some((code, _, rate)) => format!("{} ({code} {} x {rate})", item.description, item.open),
        None => item.description.clone(),
    };
    let now = Utc::now().naive_utc();
    let model = expense::ActiveModel {
        from_books: Set(false),
        payee_iban: Set(None),
        bill_received_on: Set(None),
        supplier_invoice_number: Set(None),
        iban_check: Set(None),
        confirmed_iban: Set(None),
        iban_confirmed_by: Set(None),
        payment_reference: Set(None),
        approved_iban: Set(None),
        id: Set(Uuid::new_v4().to_string()),
        expense_number: Set(Some(item.number.clone())),
        contact_id: Set(Some(item.contact_id.clone())),
        category_id: Set(None),
        description: Set(description),
        amount: Set(item.base()),
        currency_id: Set(ledger_currency_id.to_string()),
        vat_rate_id: Set(None),
        vat_amount: Set(Decimal::ZERO),
        total: Set(item.base()),
        expense_date: Set(item.date),
        due_date: Set(Some(item.due)),
        status: Set(ExpenseStatus::Approved.to_string()),
        payment_account_id: Set(None),
        receipt_url: Set(None),
        project_id: Set(None),
        journal_entry_id: Set(None),
        payment_journal_entry_id: Set(None),
        created_by: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        expense_type: Set("single".to_string()),
        purpose: Set(None),
        employee_id: Set(None),
        period_from: Set(None),
        period_to: Set(None),
        advances: Set(Decimal::ZERO),
        total_reimbursement: Set(Decimal::ZERO),
        approved_by: Set(None),
        approved_at: Set(None),
        rejected_reason: Set(None),
    };
    model.insert(db).await.map_err(db_err)?;
    Ok(true)
}

fn same_document(same: bool) -> Result<bool, AppError> {
    if same {
        return Ok(false);
    }
    Err(AppError::Validation("the number is already used for something else".to_string()))
}
