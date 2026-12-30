use konto_common::error::AppError;
use konto_core::services::expense_correction::{Answers, Change};
use konto_core::services::expense_service::ExpenseAmount;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What is left out stays; null empties supplier, category, project or VAT rate.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CorrectExpenseRequest {
    /// Total of the receipt, unless `amount_includes_vat` is false. Left out,
    /// the total stays.
    #[schema(value_type = Option<String>)]
    pub amount: Option<Decimal>,
    pub amount_includes_vat: Option<bool>,
    #[serde(default, deserialize_with = "super::nullable")]
    pub vat_rate_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "super::nullable")]
    pub category_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "super::nullable")]
    pub contact_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "super::nullable")]
    pub project_id: Option<Option<String>>,
    pub currency_id: Option<String>,
    pub description: Option<String>,
    pub expense_date: Option<String>,
    /// Asked when the VAT of an earlier quarter changes.
    pub vat_return_filed: Option<bool>,
    /// Paid expenses: the bank paid the new total, only Konto had it wrong.
    pub bank_paid_new_total: Option<bool>,
    /// What left the account, if the payment converted money.
    #[schema(value_type = Option<String>)]
    pub actual_base_amount: Option<Decimal>,
}

impl CorrectExpenseRequest {
    pub fn change(self) -> Result<Change, AppError> {
        let expense_date = self.expense_date.map(|d| d.parse()).transpose()
            .map_err(|_| AppError::Validation("Invalid expense_date".into()))?;
        Ok(Change {
            amount: self.amount.map(|a| match self.amount_includes_vat {
                Some(false) => ExpenseAmount::Net(a),
                _ => ExpenseAmount::Gross(a),
            }),
            vat_rate_id: self.vat_rate_id,
            category_id: self.category_id,
            contact_id: self.contact_id,
            project_id: self.project_id,
            currency_id: self.currency_id,
            description: self.description,
            expense_date,
            answers: Answers {
                vat_return_filed: self.vat_return_filed,
                bank_paid_new_total: self.bank_paid_new_total,
                actual_base_amount: self.actual_base_amount,
            },
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CorrectionHistoryEntry {
    /// corrected, checked or settled
    pub kind: String,
    pub at: String,
    pub user_name: Option<String>,
    #[schema(value_type = Option<String>)]
    pub old_total: Option<String>,
    #[schema(value_type = Option<String>)]
    pub new_total: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CorrectionHistory {
    /// Still to be paid, in the expense's currency; below zero the supplier owes it.
    #[schema(value_type = String)]
    pub open_difference: Decimal,
    pub entries: Vec<CorrectionHistoryEntry>,
}
