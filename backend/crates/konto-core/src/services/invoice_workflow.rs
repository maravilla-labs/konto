use chrono::Utc;
use konto_common::enums::InvoiceStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, bank_account, invoice, invoice_line};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::invoice_repo::InvoiceRepo;
use konto_db::repository::journal_repo::JournalRepo;
use rust_decimal::Decimal;
use sea_orm::{TransactionTrait, ConnectionTrait, DatabaseConnection, Set};

use super::default_account_service::DefaultAccountService;
use super::document_rate::{self, Rate};
use super::exchange_rate_service::ExchangeRateService;
use super::invoice_service::InvoiceService;
use super::journal_service::{JournalLineInput, JournalService};
use super::sales_booking::{self, Direction, SalesLine};

pub use super::invoice_payments::{amount_paid, list_payments, record_payment};

/// Reference prefix of entries behind imported open items (see `import::open_items_import`).
pub const OPEN_ITEM_REFERENCE: &str = "OPENITEM-";

/// Transition draft → sent: assign invoice number and create journal entry.
/// `given` is a rate chosen by a person for an invoice in another currency.
pub async fn send_invoice(
    db: &DatabaseConnection,
    id: &str,
    given: Option<Decimal>,
    user_id: &str,
) -> Result<(invoice::Model, Option<Rate>), AppError> {
    // Before the numbering lock: this may ask for the official rate.
    let draft = InvoiceService::get_invoice_model(db, id).await?;
    let rate = match draft.status == InvoiceStatus::Draft.as_str() {
        true => document_rate::resolve(db, draft.currency_id.as_deref(), draft.issue_date, given).await?,
        false => None,
    };
    let _numbering = super::numbering_lock::lock_numbering().await;
    let inv = InvoiceService::get_invoice_model(db, id).await?;
    if inv.status != InvoiceStatus::Draft.as_str() {
        return Err(AppError::Validation(
            "Only draft invoices can be sent".to_string(),
        ));
    }

    let lines = InvoiceRepo::find_lines_by_invoice(db, id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    // Assign invoice number
    let year = inv.issue_date.format("%Y").to_string().parse::<i32>().unwrap_or(2024);
    let inv_number = InvoiceRepo::next_invoice_number(db, year)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    // `None` in the books currency, which is booked at face value.
    let exchange_rate = rate.as_ref().map(|r| r.rate);

    // Create journal entry: Debit 1100 (Debitoren), Credit revenue + VAT
    let journal_lines = build_send_journal_lines(db, &inv, &lines, exchange_rate).await?;
    let description = format!("Invoice {inv_number}");

    let (entry, _) = JournalService::create(
        db,
        inv.issue_date,
        &description,
        Some(inv_number.clone()),
        inv.currency_id.clone(),
        exchange_rate,
        Some(user_id.to_string()),
        journal_lines,
    )
    .await?;

    JournalService::post_entry(db, &entry.id).await?;

    // Update invoice
    let now = Utc::now().naive_utc();
    let mut model: invoice::ActiveModel = inv.into();
    model.status = Set(InvoiceStatus::Sent.to_string());
    model.invoice_number = Set(Some(inv_number));
    model.journal_entry_id = Set(Some(entry.id));
    model.updated_at = Set(now);

    let result = InvoiceRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    tracing::info!(invoice_id = %id, action = "sent", rate = ?rate, "Invoice sent");
    Ok((result, rate))
}

/// Transition sent → paid
        // tracing done below: create payment journal entry.
pub async fn mark_paid(
    db: &DatabaseConnection,
    id: &str,
    payment_date: chrono::NaiveDate,
    bank_account_id: &str,
    actual_base_amount: Option<Decimal>,
    user_id: &str,
) -> Result<invoice::Model, AppError> {
    let _settling = super::settling_lock::lock_settling().await;
    let inv = InvoiceService::get_invoice_model(db, id).await?;
    if inv.status != InvoiceStatus::Sent.as_str() && inv.status != InvoiceStatus::Overdue.as_str() {
        return Err(AppError::Validation(
            "Only sent or overdue invoices can be marked as paid".to_string(),
        ));
    }

    // A credit note leaves less than the total to pay: book what is open.
    let open = super::invoice_payments::open_amount(db, &inv).await?;
    if open != inv.total {
        let payment = super::invoice_payments::Payment {
            amount: open, date: payment_date, bank_account_id, actual_base_amount,
            method: None, reference: None, bank_transaction_id: None,
        };
        let txn = db.begin().await.map_err(|e| AppError::Database(e.to_string()))?;
        super::invoice_payments::book_payment(&txn, id, payment, user_id).await?;
        txn.commit().await.map_err(|e| AppError::Database(e.to_string()))?;
        return InvoiceService::get_invoice_model(db, id).await;
    }

    let bank_account = resolve_bank_account(db, bank_account_id).await?;
    let (journal_lines, entry_rate) =
        build_payment_journal_lines(db, &inv, &bank_account, inv.total, actual_base_amount).await?;

    let inv_num = inv.invoice_number.as_deref().unwrap_or(&inv.id);
    let description = format!("Payment for {inv_num}");

    let (entry, _) = JournalService::create(
        db,
        payment_date,
        &description,
        Some(format!("PAY-{inv_num}")),
        inv.currency_id.clone(),
        entry_rate,
        Some(user_id.to_string()),
        journal_lines,
    )
    .await?;

    JournalService::post_entry(db, &entry.id).await?;

    let now = Utc::now().naive_utc();
    let mut model: invoice::ActiveModel = inv.into();
    model.status = Set(InvoiceStatus::Paid.to_string());
    model.payment_journal_entry_id = Set(Some(entry.id));
    model.updated_at = Set(now);

    let result = InvoiceRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    tracing::info!(invoice_id = %id, action = "paid", "Invoice marked as paid");
    Ok(result)
}

/// Cancel a sent/overdue invoice by creating a reversing journal entry.
pub async fn cancel_invoice(
    db: &DatabaseConnection,
    id: &str,
    user_id: &str,
) -> Result<invoice::Model, AppError> {
    let _settling = super::settling_lock::lock_settling().await;
    let inv = InvoiceService::get_invoice_model(db, id).await?;
    if inv.status != InvoiceStatus::Sent.as_str() && inv.status != InvoiceStatus::Overdue.as_str() {
        return Err(AppError::Validation(
            "Only sent or overdue invoices can be cancelled".to_string(),
        ));
    }

    // Revenue of an imported open item was booked in the old system. There is
    // nothing here to reverse, and 1100 would silently keep the amount.
    let entry = match inv.journal_entry_id.as_deref() {
        Some(je_id) => Some(JournalService::get_by_id(db, je_id).await?.0),
        None => None,
    };
    let entry = entry
        .filter(|e| !e.reference.as_deref().unwrap_or_default().starts_with(OPEN_ITEM_REFERENCE))
        .ok_or_else(|| {
            AppError::Validation(
                "This invoice was taken over as an open item. Book the correction in the journal."
                    .to_string(),
            )
        })?;
    JournalService::reverse_entry(db, &entry.id, user_id).await?;
    super::reminder_fee::waive_open(db, &inv, user_id).await?;

    let now = Utc::now().naive_utc();
    let mut model: invoice::ActiveModel = inv.into();
    model.status = Set(InvoiceStatus::Cancelled.to_string());
    model.updated_at = Set(now);

    let result = InvoiceRepo::update(db, model)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    tracing::info!(invoice_id = %id, action = "cancelled", "Invoice cancelled");
    Ok(result)
}

// --- helpers ---

async fn find_account_by_number(
    db: &impl ConnectionTrait,
    number: i32,
) -> Result<account::Model, AppError> {
    AccountRepo::find_by_number(db, number)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound(format!("Account {number} not found")))
}

pub(super) async fn resolve_bank_account(
    db: &impl ConnectionTrait,
    bank_account_id: &str,
) -> Result<bank_account::Model, AppError> {
    let account = BankAccountRepo::find_by_id(db, bank_account_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound("Bank account not found".to_string()))?;
    if account.account_id.is_none() {
        return Err(AppError::Validation(
            "Bank account has no linked ledger account".to_string(),
        ));
    }
    Ok(account)
}

/// The exchange rate (base units per 1 invoice-currency unit) recorded on the
/// invoice's original send journal entry — payments must clear the receivable
/// at that same rate, not a freshly looked-up "latest" rate, or the receivable
/// would never zero out exactly.
pub(super) async fn original_invoice_exchange_rate(
    db: &impl ConnectionTrait,
    inv: &invoice::Model,
) -> Result<Option<Decimal>, AppError> {
    let Some(entry_id) = inv.journal_entry_id.as_deref() else {
        return Ok(None);
    };
    let entry = JournalRepo::find_entry_by_id(db, entry_id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(entry.and_then(|e| e.exchange_rate))
}

/// A bank account or invoice without a currency is in the ledger currency.
pub(super) async fn currency_or_base(
    db: &impl ConnectionTrait,
    currency_id: &Option<String>,
) -> Result<String, AppError> {
    match currency_id {
        Some(id) => Ok(id.clone()),
        None => Ok(ExchangeRateService::base_currency(db).await?.id),
    }
}

/// Build the journal lines that clear (all or part of) an invoice's receivable
/// into a bank account, handling currency:
/// - bank account currency matches the invoice's currency (or both are the base
///   currency): the value just moves at the invoice's original booking rate,
///   no gain/loss recognized yet.
/// - bank account currency differs (money was converted on the way in, e.g. a
///   EUR invoice paid directly into a CHF account): the caller must supply the
///   real base-currency amount received, and the difference against the
///   original booking rate is realized immediately as FX gain/loss.
pub(super) async fn build_payment_journal_lines(
    db: &impl ConnectionTrait,
    inv: &invoice::Model,
    bank_account: &bank_account::Model,
    amount_in_invoice_currency: Decimal,
    actual_base_amount: Option<Decimal>,
) -> Result<(Vec<JournalLineInput>, Option<Decimal>), AppError> {
    let debitoren = find_account_by_number(db, 1100).await?;
    let bank_gl_account_id = bank_account
        .account_id
        .clone()
        .expect("checked by resolve_bank_account");

    let original_rate = original_invoice_exchange_rate(db, inv).await?;
    let rate = original_rate.unwrap_or(Decimal::ONE);
    let base_amount_cleared = (amount_in_invoice_currency * rate).round_dp(2);

    let same_currency =
        currency_or_base(db, &bank_account.currency_id).await? == currency_or_base(db, &inv.currency_id).await?;

    if same_currency {
        let lines = vec![
            JournalLineInput {
                account_id: bank_gl_account_id,
                debit_amount: base_amount_cleared,
                credit_amount: Decimal::ZERO,
                description: Some("Payment received".to_string()),
                vat_rate_id: None,
            },
            JournalLineInput {
                account_id: debitoren.id.clone(),
                debit_amount: Decimal::ZERO,
                credit_amount: base_amount_cleared,
                description: Some("Payment received".to_string()),
                vat_rate_id: None,
            },
        ];
        return Ok((lines, original_rate));
    }

    let actual = actual_base_amount.ok_or_else(|| {
        AppError::Validation(
            "This payment converts currency (the bank account's currency differs from the \
             invoice's) — the actual amount received must be provided"
                .to_string(),
        )
    })?;
    let diff = (actual - base_amount_cleared).round_dp(2);

    let mut lines = vec![
        JournalLineInput {
            account_id: bank_gl_account_id,
            debit_amount: actual,
            credit_amount: Decimal::ZERO,
            description: Some("Payment received".to_string()),
            vat_rate_id: None,
        },
        JournalLineInput {
            account_id: debitoren.id.clone(),
            debit_amount: Decimal::ZERO,
            credit_amount: base_amount_cleared,
            description: Some("Payment received".to_string()),
            vat_rate_id: None,
        },
    ];

    if diff > Decimal::ZERO {
        let fx_gain = DefaultAccountService::get_by_key(db, "fx_gain_account")
            .await?
            .and_then(|d| d.account_id)
            .ok_or_else(|| AppError::Validation("fx_gain_account not configured".to_string()))?;
        lines.push(JournalLineInput {
            account_id: fx_gain,
            debit_amount: Decimal::ZERO,
            credit_amount: diff,
            description: Some("Realized FX gain".to_string()),
            vat_rate_id: None,
        });
    } else if diff < Decimal::ZERO {
        let fx_loss = DefaultAccountService::get_by_key(db, "fx_loss_account")
            .await?
            .and_then(|d| d.account_id)
            .ok_or_else(|| AppError::Validation("fx_loss_account not configured".to_string()))?;
        lines.push(JournalLineInput {
            account_id: fx_loss,
            debit_amount: diff.abs(),
            credit_amount: Decimal::ZERO,
            description: Some("Realized FX loss".to_string()),
            vat_rate_id: None,
        });
    }

    // Mixed rates within one entry (original booking rate for the receivable vs.
    // the actual conversion outcome for the bank/gain-loss lines) — skip the
    // uniform per-line currency_amount annotation rather than mislabel it.
    Ok((lines, None))
}

async fn build_send_journal_lines(
    db: &DatabaseConnection,
    inv: &invoice::Model,
    lines: &[invoice_line::Model],
    exchange_rate: Option<Decimal>,
) -> Result<Vec<JournalLineInput>, AppError> {
    let receivable = find_account_by_number(db, 1100).await?;
    let vat_liability = find_account_by_number(db, 2200).await?;
    let lines = lines
        .iter()
        .map(|l| SalesLine {
            account_id: l.account_id.clone(),
            net: l.line_total,
            description: l.description.clone(),
            vat_rate_id: l.vat_rate_id.clone(),
        })
        .collect();
    Ok(sales_booking::journal_lines(
        Direction::Invoice, &receivable.id, &vat_liability.id, lines, inv.vat_amount, exchange_rate,
    ))
}
