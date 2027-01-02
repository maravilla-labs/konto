use konto_core::services::expense_service::ExpenseAmount;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExpenseResponse {
    pub id: String,
    pub expense_number: Option<String>,
    /// `single` (a bill) or `report` (expenses of an employee).
    pub expense_type: String,
    pub contact_id: Option<String>,
    pub category_id: Option<String>,
    pub description: String,
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub currency_id: String,
    pub vat_rate_id: Option<String>,
    #[schema(value_type = String)]
    pub vat_amount: Decimal,
    #[schema(value_type = String)]
    pub total: Decimal,
    pub expense_date: String,
    pub due_date: Option<String>,
    pub status: String,
    pub payment_account_id: Option<String>,
    pub receipt_url: Option<String>,
    pub project_id: Option<String>,
    pub journal_entry_id: Option<String>,
    pub payment_journal_entry_id: Option<String>,
    pub created_by: Option<String>,
    pub payee_iban: Option<String>,
    pub payment_reference: Option<String>,
    pub bill_received_on: Option<String>,
    /// Made from bookings that existed; nothing was booked for it.
    pub from_books: bool,
    /// Why a person has to confirm the IBAN before paying
    pub iban_check: Option<String>,
    /// The number on the supplier's bill
    pub supplier_invoice_number: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExpenseDetailResponse {
    #[serde(flatten)]
    pub expense: ExpenseResponse,
    pub contact_name: Option<String>,
    pub category_name: Option<String>,
    pub project_name: Option<String>,
    /// The IBAN that approving confirms. Not shown to employees.
    pub pay_to_iban: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateExpenseRequest {
    pub contact_id: Option<String>,
    pub category_id: Option<String>,
    pub description: String,
    /// Without VAT, unless `amount_includes_vat` is set.
    #[schema(value_type = String)]
    pub amount: Decimal,
    /// `amount` is the total of the receipt.
    pub amount_includes_vat: Option<bool>,
    pub currency_id: String,
    pub vat_rate_id: Option<String>,
    pub expense_date: String,
    pub due_date: Option<String>,
    pub project_id: Option<String>,
    /// IBAN on this bill, if it differs from the supplier's.
    pub payee_iban: Option<String>,
    /// QR reference, creditor reference (RF) or message to the supplier.
    pub payment_reference: Option<String>,
    /// The day the bill arrived (YYYY-MM-DD). If the VAT return of
    /// `expense_date` was handed in before that, the input VAT counts on this day.
    pub bill_received_on: Option<String>,
}

pub type UpdateExpenseRequest = CreateExpenseRequest;

impl CreateExpenseRequest {
    pub fn expense_amount(&self) -> ExpenseAmount {
        if self.amount_includes_vat == Some(true) { ExpenseAmount::Gross(self.amount) } else { ExpenseAmount::Net(self.amount) }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExpenseListParams {
    #[param(default = 1, minimum = 1)]
    pub page: Option<u64>,
    #[param(default = 50, minimum = 1, maximum = 200)]
    pub per_page: Option<u64>,
    pub status: Option<String>,
    pub category_id: Option<String>,
    pub contact_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub search: Option<String>,
    pub format: Option<String>,
}

impl ExpenseListParams {
    pub fn page(&self) -> u64 {
        self.page.unwrap_or(1).max(1)
    }

    pub fn per_page(&self) -> u64 {
        self.per_page.unwrap_or(50).clamp(1, 200)
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PayExpenseRequest {
    pub payment_account_id: String,
    /// YYYY-MM-DD, today if missing.
    pub payment_date: Option<String>,
    /// What left the account in the ledger currency, if the payment converted money.
    #[schema(value_type = Option<String>)]
    pub actual_base_amount: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExpenseCategoryResponse {
    pub id: String,
    pub name: String,
    pub account_id: Option<String>,
    pub is_active: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateExpenseCategoryRequest {
    pub name: String,
    pub account_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateExpenseCategoryRequest {
    pub name: String,
    pub account_id: Option<String>,
    pub is_active: bool,
}

impl From<konto_db::entities::expense::Model> for ExpenseResponse {
    fn from(m: konto_db::entities::expense::Model) -> Self {
        Self {
            id: m.id,
            expense_number: m.expense_number,
            expense_type: m.expense_type,
            contact_id: m.contact_id,
            category_id: m.category_id,
            description: m.description,
            amount: m.amount,
            currency_id: m.currency_id,
            vat_rate_id: m.vat_rate_id,
            vat_amount: m.vat_amount,
            total: m.total,
            expense_date: m.expense_date.to_string(),
            due_date: m.due_date.map(|d| d.to_string()),
            status: m.status,
            payment_account_id: m.payment_account_id,
            receipt_url: m.receipt_url,
            project_id: m.project_id,
            journal_entry_id: m.journal_entry_id,
            payment_journal_entry_id: m.payment_journal_entry_id,
            created_by: m.created_by,
            payee_iban: m.payee_iban,
            payment_reference: m.payment_reference,
            bill_received_on: m.bill_received_on.map(|d| d.to_string()),
            from_books: m.from_books,
            supplier_invoice_number: m.supplier_invoice_number,
            iban_check: m.iban_check,
        }
    }
}

impl From<konto_db::entities::expense_category::Model> for ExpenseCategoryResponse {
    fn from(m: konto_db::entities::expense_category::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            account_id: m.account_id,
            is_active: m.is_active,
        }
    }
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct ApproveExpenseRequest {
    /// The `pay_to_iban` the approver was shown. Refused if another one applies now.
    pub pay_to_iban: Option<String>,
    /// Books currency per 1 unit of the expense's currency. Left out, the rate of
    /// the expense date is taken.
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<rust_decimal::Decimal>,
}
