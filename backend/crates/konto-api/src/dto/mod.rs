pub mod api_key;
pub mod auth;
pub mod account;
pub mod contact;
pub mod document_rate;
pub mod exchange_rate;
pub mod fiscal_year;
pub mod journal;
pub mod project;
pub mod report;
pub mod import;
pub mod time_entry;
pub mod invoice;
pub mod settings;
pub mod template;
pub mod document;
pub mod user;
pub mod email;
pub mod audit;
pub mod recurring_invoice;
pub mod dashboard_charts;
pub mod credit_note;
pub mod email_template;
pub mod contact_tag;
pub mod contact_person;
pub mod expense;
pub mod expense_correction;
pub mod expense_books;
pub mod expense_payment;
pub mod dunning;
pub mod bank_transaction;
pub mod vat_rate;
pub mod currency;
pub mod activity_type;
pub mod invoice_payment;
pub mod default_account;
pub mod journal_attachment;
pub mod annual_report;
pub mod contact_relationship;
pub mod rate_function;
pub mod project_member;
pub mod project_item;
pub mod project_milestone;
pub mod project_document;
pub mod timesheet;
pub mod project_activity_type;
pub mod fixed_asset;
pub mod employee;
pub mod employee_leave;
pub mod payroll_correction;
pub mod payroll_settings;
pub mod thirteenth_accrual;
pub mod payroll_run;
pub mod payout_entry;
pub mod project_budget;
pub mod project_sub_status;
pub mod setup;
pub mod currency_exchange;

/// A field that may be emptied: left out it stays as it is, `null` or an empty
/// text empties it.
pub(crate) fn nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    use serde::Deserialize;
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.is_null() || value == "" {
        return Ok(Some(None));
    }
    T::deserialize(value).map(|value| Some(Some(value))).map_err(serde::de::Error::custom)
}
