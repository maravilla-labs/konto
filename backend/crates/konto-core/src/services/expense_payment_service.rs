//! Payment files for approved, unpaid expenses. Exporting records what was sent
//! but never marks an expense as paid; that follows from the bank statement.

use std::collections::{HashMap, HashSet};

use chrono::{NaiveDate, NaiveDateTime, Utc};
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_db::entities::{currency, expense, expense_payment_export};
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::contact_repo::ContactRepo;
use konto_db::repository::expense_repo::ExpenseRepo;
use konto_db::repository::settings_repo::SettingsRepo;
use rust_decimal::{Decimal, RoundingStrategy};
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter, QueryOrder, Set};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::audit_service::AuditService;
use super::expense_payee::{find_payee, iban_to_pay, iban_unconfirmed, Payee};
use super::expense_service::ExpenseService;
use super::iban::{normalize_iban, parse_optional_iban};
use super::pain_001_payment::{Payment, PaymentProblem, Remittance};
use super::pain_001_service::company_party;
use super::pain_001_xml::{write_pain_001, Batch, Debtor, Pain001File};

/// One export at a time, so a double click cannot slip past the warning.
static EXPORTING: Mutex<()> = Mutex::const_new(());

/// An approved expense, ready to pay or with the reason why it is not.
pub struct OpenPayment {
    pub expense: expense::Model,
    pub payee_name: Option<String>,
    pub iban: Option<String>,
    pub currency: String,
    pub amount: Decimal,
    pub payment: Result<Payment, PaymentProblem>,
    pub last_exported_at: Option<NaiveDateTime>,
}

impl OpenPayment {
    /// The money would go to another account than the one that was approved.
    /// Nothing is known about expenses approved before migration 000101.
    pub fn iban_changed(&self) -> bool {
        self.iban.is_some() && self.iban != self.expense.approved_iban
    }
}

pub struct ExportRequest {
    pub expense_ids: Vec<String>,
    pub bank_account_id: String,
    pub execution_date: NaiveDate,
    /// The user has seen that some of these were exported before.
    pub repeat_confirmed: bool,
    /// Expense id to the IBAN the user accepted although it was not the approved
    /// one. Naming the IBAN keeps a later change from slipping through.
    pub confirmed_ibans: HashMap<String, String>,
}

pub struct ExpensePaymentService;

impl ExpensePaymentService {
    pub async fn list_open(db: &DatabaseConnection) -> Result<Vec<OpenPayment>, AppError> {
        let expenses = expense::Entity::find()
            .filter(expense::Column::Status.eq(ExpenseStatus::Approved.as_str()))
            .order_by_asc(expense::Column::DueDate)
            .order_by_asc(expense::Column::ExpenseNumber)
            .all(db)
            .await
            .map_err(db_error)?;
        let mut open = Vec::with_capacity(expenses.len());
        for e in expenses {
            open.push(resolve(db, e).await?);
        }
        Ok(open)
    }

    /// Cleans and checks the IBAN and reference of a bill before it is saved.
    /// Blank values clear the field.
    pub async fn check_details(
        db: &DatabaseConnection,
        contact_id: Option<&str>,
        iban: Option<&str>,
        reference: Option<&str>,
    ) -> Result<(Option<String>, Option<String>), AppError> {
        let iban = parse_optional_iban(iban.unwrap_or_default())?;
        let reference = reference.map(str::trim).filter(|r| !r.is_empty()).map(String::from);
        let supplier = match contact_id {
            Some(id) => ContactRepo::find_by_id(db, id).await.map_err(db_error)?,
            None => None,
        };
        let pay_to = iban.clone().or(supplier.and_then(|c| c.iban));
        if let (Some(pay_to), Some(reference)) = (pay_to, &reference) {
            Remittance::new(&pay_to, reference, "")
                .map_err(|e| AppError::Validation(format!("Payment details: {}", e.message())))?;
        }
        Ok((iban, reference))
    }

    /// Where the payment would go now: the approver should see it.
    pub async fn pay_to(
        db: &DatabaseConnection,
        e: &expense::Model,
    ) -> Result<Option<String>, AppError> {
        Ok(iban_to_pay(e, find_payee(db, e).await?.as_ref()))
    }

    /// `None` leaves a field as it is. Possible until the expense is paid, because
    /// the details are often completed only when paying.
    pub async fn set_details(
        db: &DatabaseConnection,
        id: &str,
        iban: Option<&str>,
        reference: Option<&str>,
    ) -> Result<expense::Model, AppError> {
        let _settling = super::settling_lock::lock_settling().await;
        let existing = ExpenseService::get_expense_model(db, id).await?;
        if iban.is_none() && reference.is_none() {
            return Ok(existing);
        }
        if existing.status != ExpenseStatus::Pending.as_str()
            && existing.status != ExpenseStatus::Approved.as_str()
        {
            return Err(AppError::Validation(
                "Payment details can only be changed before the expense is paid".into(),
            ));
        }
        let (iban, reference) = Self::check_details(
            db,
            existing.contact_id.as_deref(),
            iban.or(existing.payee_iban.as_deref()),
            reference.or(existing.payment_reference.as_deref()),
        )
        .await?;
        let changed = iban != existing.payee_iban;
        let mut model: expense::ActiveModel = existing.into();
        if changed {
            // Another account needs another confirmation.
            model.confirmed_iban = Set(None);
            model.iban_confirmed_by = Set(None);
        }
        model.payee_iban = Set(iban);
        model.payment_reference = Set(reference);
        model.updated_at = Set(Utc::now().naive_utc());
        ExpenseRepo::update(db, model).await.map_err(db_error)
    }

    pub async fn export(
        db: &DatabaseConnection,
        request: ExportRequest,
        user_id: &str,
    ) -> Result<Pain001File, AppError> {
        let _one_at_a_time = EXPORTING.lock().await;

        if request.execution_date < chrono::Local::now().date_naive() {
            return Err(AppError::Validation("The payment date is in the past".into()));
        }
        let mut ids = request.expense_ids;
        let mut seen = HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));

        let mut payments = Vec::with_capacity(ids.len());
        let mut exported_before = Vec::new();
        let (mut unconfirmed, mut confirmed) = (Vec::new(), Vec::new());
        for id in &ids {
            let e = ExpenseService::get_expense_model(db, id).await?;
            let label = e.expense_number.clone().unwrap_or_else(|| e.id.clone());
            if e.status != ExpenseStatus::Approved.as_str() {
                return Err(AppError::Validation(format!("{label} is not approved and unpaid")));
            }
            // Older versions let the journal take the booking back.
            super::journal_reversal::ensure_booked(db, e.journal_entry_id.as_deref()).await?;
            let open = resolve(db, e).await?;
            if let Some(iban) = open.iban.as_ref().filter(|_| open.iban_changed()) {
                let approved = open.expense.approved_iban.clone();
                if request.confirmed_ibans.get(id).map(|i| normalize_iban(i)).as_ref() == Some(iban) {
                    confirmed.push((id.clone(), approved, iban.clone()));
                } else {
                    let approved = approved.as_deref().unwrap_or("none");
                    unconfirmed.push(format!("{label} (approved: {approved}, now: {iban})"));
                }
            }
            payments.push(
                open.payment
                    .map_err(|e| AppError::Validation(format!("{label}: {}", e.message())))?,
            );
            if open.last_exported_at.is_some() {
                exported_before.push(label);
            }
        }
        if payments.is_empty() {
            return Err(AppError::Validation("No expenses selected".into()));
        }
        if !unconfirmed.is_empty() {
            return Err(AppError::Conflict(format!(
                "The IBAN is not the approved one: {}",
                unconfirmed.join(", ")
            )));
        }
        if !exported_before.is_empty() && !request.repeat_confirmed {
            return Err(AppError::Conflict(format!(
                "Already in an earlier payment file: {}",
                exported_before.join(", ")
            )));
        }

        let company = SettingsRepo::find(db)
            .await
            .map_err(db_error)?
            .ok_or_else(|| AppError::NotFound("Company settings not found".into()))?;
        let account = BankAccountRepo::find_by_id(db, &request.bank_account_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| AppError::NotFound("Bank account not found".into()))?;
        let debtor = Debtor {
            party: company_party(&company),
            iban: account.iban,
            bic: account.bic,
            clearing_number: None,
        };
        // One booking per bill, so each can be matched on the bank statement.
        let batch = Batch {
            execution_date: request.execution_date.to_string(),
            category_purpose: None,
            single_booking: true,
            payments: &payments,
        };
        let file = write_pain_001(&debtor, &batch)?;

        let now = Utc::now().naive_utc();
        let records = ids.into_iter().zip(&payments).map(|(expense_id, p)| {
            expense_payment_export::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                message_id: Set(file.message_id.clone()),
                expense_id: Set(expense_id),
                bank_account_id: Set(request.bank_account_id.clone()),
                iban: Set(p.iban.clone()),
                currency: Set(p.currency.clone()),
                amount: Set(p.amount),
                execution_date: Set(request.execution_date),
                created_by: Set(Some(user_id.to_string())),
                created_at: Set(now),
            }
        });
        expense_payment_export::Entity::insert_many(records).exec(db).await.map_err(db_error)?;
        for (id, approved, iban) in confirmed {
            let old = serde_json::json!({ "approved_iban": approved }).to_string();
            let new = serde_json::json!({ "iban": iban, "file": file.message_id }).to_string();
            AuditService::log(
                db, Some(user_id), "confirm_changed_iban", "expense", Some(&id), Some(&old), Some(&new),
            )
            .await?;
        }
        Ok(file)
    }
}

async fn resolve(db: &DatabaseConnection, e: expense::Model) -> Result<OpenPayment, AppError> {
    let payee = find_payee(db, &e).await?;
    let currency = currency::Entity::find_by_id(&e.currency_id)
        .one(db)
        .await
        .map_err(db_error)?
        .map(|c| c.code)
        .unwrap_or_default();
    let amount = if e.expense_type == "report" { e.total_reimbursement } else { e.total };
    let amount = amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let last_exported_at = expense_payment_export::Entity::find()
        .filter(expense_payment_export::Column::ExpenseId.eq(&e.id))
        .order_by_desc(expense_payment_export::Column::CreatedAt)
        .one(db)
        .await
        .map_err(db_error)?
        .map(|r| r.created_at);

    let iban = iban_to_pay(&e, payee.as_ref());
    let payee_name = payee.as_ref().map(|p| p.party.name.clone());
    let payment = match iban_unconfirmed(&e, iban.as_deref()) {
        true => Err(PaymentProblem::IbanUnconfirmed),
        false => build_payment(&e, payee, iban.clone(), &currency, amount),
    };
    Ok(OpenPayment { expense: e, payee_name, iban, currency, amount, payment, last_exported_at })
}

fn build_payment(
    e: &expense::Model,
    payee: Option<Payee>,
    iban: Option<String>,
    currency: &str,
    amount: Decimal,
) -> Result<Payment, PaymentProblem> {
    let mut payee = payee.ok_or(PaymentProblem::Payee)?;
    let iban = iban.ok_or(PaymentProblem::IbanMissing)?;
    // As for VAT, a contact without a country is a Swiss one, but only if the
    // account is there too.
    if payee.party.country.trim().is_empty() && matches!(iban.get(..2), Some("CH" | "LI")) {
        payee.party.country = iban[..2].to_string();
    }
    let number = e.expense_number.clone().unwrap_or_else(|| e.id.clone());
    let reference = e.payment_reference.as_deref().unwrap_or_default();
    let payment = Payment {
        remittance: Remittance::new(&iban, reference, &number)?,
        end_to_end_id: number,
        amount,
        currency: currency.to_string(),
        creditor: payee.party,
        // The employee's BIC belongs to the employee's own account only.
        bic: payee.bic.filter(|_| e.payee_iban.is_none()),
        iban,
    };
    payment.check()?;
    Ok(payment)
}

fn db_error(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}
