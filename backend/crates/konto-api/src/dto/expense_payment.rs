use std::collections::HashMap;

use konto_core::services::expense_payment_service::OpenPayment;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// An approved, unpaid expense as it would go into a payment file.
#[derive(Debug, Serialize, ToSchema)]
pub struct OpenPaymentResponse {
    pub expense_id: String,
    pub expense_number: Option<String>,
    pub expense_type: String,
    pub description: String,
    pub due_date: Option<String>,
    pub payee_name: Option<String>,
    /// IBAN that is paid: the one of the bill, else of the supplier or employee.
    pub iban: Option<String>,
    /// IBAN at approval; absent if there was none or it was not recorded.
    pub approved_iban: Option<String>,
    /// The IBAN is not the approved one, so the export needs a confirmation.
    pub iban_changed: bool,
    /// IBAN given on this bill only.
    pub payee_iban: Option<String>,
    pub payment_reference: Option<String>,
    pub currency: String,
    #[schema(value_type = String)]
    pub amount: Decimal,
    /// Code of what is missing or wrong; absent when the expense can be paid.
    pub problem: Option<String>,
    /// UTC time of the latest payment file with this expense.
    pub last_exported_at: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PaymentDetailsRequest {
    /// Absent leaves the field as it is, blank clears it.
    pub payee_iban: Option<String>,
    pub payment_reference: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ExportPaymentsRequest {
    pub expense_ids: Vec<String>,
    pub bank_account_id: String,
    pub execution_date: String,
    /// Required when one of the expenses was exported before.
    #[serde(default)]
    pub repeat_confirmed: bool,
    /// Expense id to IBAN, for each expense whose IBAN is not the approved one.
    #[serde(default)]
    pub confirmed_ibans: HashMap<String, String>,
}

impl From<OpenPayment> for OpenPaymentResponse {
    fn from(p: OpenPayment) -> Self {
        let iban_changed = p.iban_changed();
        Self {
            expense_id: p.expense.id,
            expense_number: p.expense.expense_number,
            expense_type: p.expense.expense_type,
            description: p.expense.description,
            due_date: p.expense.due_date.map(|d| d.to_string()),
            payee_name: p.payee_name,
            iban: p.iban,
            approved_iban: p.expense.approved_iban,
            iban_changed,
            payee_iban: p.expense.payee_iban,
            payment_reference: p.expense.payment_reference,
            currency: p.currency,
            amount: p.amount,
            problem: p.payment.err().map(|e| e.code().to_string()),
            last_exported_at: p
                .last_exported_at
                .map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
        }
    }
}
