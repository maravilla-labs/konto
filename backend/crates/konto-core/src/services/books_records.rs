//! Expense records for bookings that exist. Nothing is ever booked here: a record
//! points to its entries, and deleting or cancelling it only lets them go.

use chrono::{Datelike, Utc};
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_db::entities::{contact, expense, expense_book_link};
use konto_db::repository::expense_category_repo::ExpenseCategoryRepo;
use konto_db::repository::expense_repo::ExpenseRepo;
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::books_proposals::{self, Proposal};
use super::books_scan::db_err;

pub const MOST_AT_ONCE: usize = 500;

/// What the person confirmed for one entry. Amounts and VAT come from the books.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    pub entry_id: String,
    pub contact_id: Option<String>,
    /// Without one, the category of the booked account.
    pub category_id: Option<String>,
    pub description: Option<String>,
    /// For a supplier debt: "paid" or "open".
    pub status: Option<String>,
    /// The booking that paid it.
    pub payment_entry_id: Option<String>,
    /// Record it although an expense without booking looks like the same.
    pub not_a_duplicate: bool,
}

struct Payment {
    status: ExpenseStatus,
    account_id: Option<String>,
    entry_id: Option<String>,
}

fn payment(p: &Proposal, choice: &Choice) -> Result<Payment, AppError> {
    let refuse = |why: &str| Err(AppError::Validation(format!("{} {}: {why}", p.date, p.description)));
    let paid = |account_id, entry_id| Ok(Payment { status: ExpenseStatus::Paid, account_id, entry_id });
    let open = || {
        if !p.can_be_open {
            return refuse("this purchase is not owed to a supplier in the books, so it cannot be open");
        }
        Ok(Payment { status: ExpenseStatus::Approved, account_id: None, entry_id: None })
    };
    if p.payment == "direct" {
        return match (choice.status.as_deref(), &choice.payment_entry_id) {
            (None | Some("paid"), None) => paid(p.payment_account_id.clone(), Some(p.entry_id.clone())),
            _ => refuse("the booking itself paid it"),
        };
    }
    match (choice.status.as_deref(), &choice.payment_entry_id) {
        (None | Some("paid"), Some(id)) => match p.payments.iter().find(|x| &x.entry_id == id) {
            Some(x) => paid(x.account_id.clone(), Some(x.entry_id.clone())),
            None => refuse("that booking does not pay this amount"),
        },
        (Some("paid"), None) => paid(None, None),
        (Some("open"), None) => open(),
        (None, None) if p.payments.is_empty() && p.can_be_open => open(),
        _ => refuse("say whether it is paid or still open"),
    }
}

/// A record as it would be made.
pub struct Planned {
    pub proposal: Proposal,
    pub choice: Choice,
    pub status: ExpenseStatus,
    pub payment_account_id: Option<String>,
    pub payment_entry_id: Option<String>,
}

impl Planned {
    fn links(&self) -> Vec<(String, &'static str)> {
        let p = &self.proposal;
        let mut links = vec![(p.entry_id.clone(), "purchase")];
        links.extend(p.vat_entry_ids.iter().map(|id| (id.clone(), "vat")));
        links.extend(self.payment_entry_id.iter().filter(|id| **id != p.entry_id).map(|id| (id.clone(), "payment")));
        links
    }
}

/// Checks every choice against the books as they are now. Writes nothing.
pub async fn plan(db: &impl ConnectionTrait, choices: &[Choice]) -> Result<Vec<Planned>, AppError> {
    if choices.is_empty() || choices.len() > MOST_AT_ONCE {
        return Err(AppError::Validation(format!("Choose between 1 and {MOST_AT_ONCE} bookings")));
    }
    let proposals: HashMap<String, Proposal> =
        books_proposals::all(db).await?.into_iter().map(|p| (p.entry_id.clone(), p)).collect();
    let mut used = HashSet::new();
    let mut planned = Vec::with_capacity(choices.len());
    for choice in choices {
        let p = proposals.get(&choice.entry_id).ok_or_else(|| {
            AppError::Conflict("A chosen booking already has a record or is no longer a purchase. Load the list again".into())
        })?;
        if let Some(number) = p.duplicate_of.as_ref().filter(|_| !choice.not_a_duplicate) {
            return Err(AppError::Validation(format!(
                "{} {}: expense {number} has no booking and looks like the same purchase. Delete it, or confirm that it is another one",
                p.date, p.description
            )));
        }
        let pay = payment(p, choice)?;
        let one = Planned {
            proposal: p.clone(),
            choice: choice.clone(),
            status: pay.status,
            payment_account_id: pay.account_id,
            payment_entry_id: pay.entry_id,
        };
        if !one.links().into_iter().all(|(id, _)| used.insert(id)) {
            return Err(AppError::Validation(format!("{} {}: this booking is chosen twice", p.date, p.description)));
        }
        planned.push(one);
    }
    Ok(planned)
}

/// All of them or none. `expected_total` is the sum the person saw.
pub async fn create(
    db: &DatabaseConnection,
    choices: &[Choice],
    expected_total: Decimal,
    user_id: &str,
) -> Result<Vec<expense::Model>, AppError> {
    let _matching = super::settling_lock::lock_matching().await;
    let _settling = super::settling_lock::lock_settling().await;
    let _numbering = super::numbering_lock::lock_numbering().await;
    let txn = db.begin().await.map_err(db_err)?;
    let planned = plan(&txn, choices).await?;
    if planned.iter().map(|p| p.proposal.total).sum::<Decimal>() != expected_total {
        return Err(AppError::Conflict("The amounts are not the ones shown. Load the list again".into()));
    }
    let mut made = Vec::with_capacity(planned.len());
    for one in planned {
        let record = insert(&txn, &one, user_id).await?;
        for (entry_id, role) in one.links() {
            expense_book_link::ActiveModel {
                journal_entry_id: Set(entry_id),
                expense_id: Set(record.id.clone()),
                role: Set(role.to_string()),
            }
            .insert(&txn)
            .await
            .map_err(db_err)?;
        }
        made.push(record);
    }
    txn.commit().await.map_err(db_err)?;
    tracing::info!(count = made.len(), action = "created_from_books", "Expense records created");
    Ok(made)
}

async fn insert(
    db: &impl ConnectionTrait,
    planned: &Planned,
    user_id: &str,
) -> Result<expense::Model, AppError> {
    let (p, choice) = (&planned.proposal, &planned.choice);
    let category_id = choice.category_id.clone().or_else(|| p.category_id.clone());
    if let Some(id) = &category_id {
        ExpenseCategoryRepo::find_by_id(db, id).await.map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Expense category not found".into()))?;
    }
    if let Some(id) = &choice.contact_id {
        contact::Entity::find_by_id(id).one(db).await.map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    }
    let description = choice.description.as_deref().map(str::trim).filter(|d| !d.is_empty()).unwrap_or(&p.description);
    let number = ExpenseRepo::next_expense_number(db, p.date.year()).await.map_err(db_err)?;
    let now = Utc::now().naive_utc();
    let model = expense::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        expense_number: Set(Some(number)),
        contact_id: Set(choice.contact_id.clone()),
        category_id: Set(category_id),
        description: Set(description.to_string()),
        amount: Set(p.amount),
        supplier_invoice_number: Set(None),
        iban_check: Set(None),
        confirmed_iban: Set(None),
        iban_confirmed_by: Set(None),
        currency_id: Set(p.currency_id.clone()),
        vat_rate_id: Set(p.vat_rate_id.clone()),
        vat_amount: Set(p.vat_amount),
        total: Set(p.total),
        expense_date: Set(p.date),
        due_date: Set(None),
        status: Set(planned.status.to_string()),
        payment_account_id: Set(planned.payment_account_id.clone()),
        receipt_url: Set(None),
        project_id: Set(None),
        journal_entry_id: Set(Some(p.entry_id.clone())),
        payment_journal_entry_id: Set(planned.payment_entry_id.clone()),
        created_by: Set(Some(user_id.to_string())),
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
        payee_iban: Set(None),
        payment_reference: Set(None),
        approved_iban: Set(None),
        from_books: Set(true),
        bill_received_on: Set(None),
    };
    ExpenseRepo::create(db, model).await.map_err(db_err)
}
