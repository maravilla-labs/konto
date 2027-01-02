pub mod api_key_handler;
pub mod auth_handler;
pub mod account_handler;
pub mod contact_handler;
pub mod exchange_rate_handler;
pub mod currency_exchange_handler;
pub mod fiscal_year_handler;
pub mod journal_handler;
pub mod project_handler;
pub mod report_handler;
pub mod report_notice_handler;
pub mod test_mail_handler;
pub mod import_handler;
pub mod time_entry_handler;
pub mod invoice_handler;
pub mod invoice_preview_handler;
pub mod settings_handler;
pub mod bank_account_handler;
pub mod template_handler;
pub mod document_handler;
pub mod user_handler;
pub mod einvoice_handler;
pub mod email_handler;
pub mod audit_handler;
pub mod recurring_invoice_handler;
pub mod credit_note_handler;
pub mod email_template_handler;
pub mod dashboard_charts_handler;
pub mod expense_handler;
pub mod open_item_handler;
pub mod expense_correction_handler;
pub mod expense_books_handler;
pub mod expense_payment_handler;
pub mod expense_category_handler;
pub mod contact_tag_handler;
pub mod contact_person_handler;
pub mod contact_sub_handler;
pub mod dunning_handler;
mod bank_answers;
pub mod bank_import_handler;
pub mod bank_suggestion_handler;
pub mod bank_transaction_handler;
pub mod vat_rate_handler;
pub mod zip_files;
pub mod currency_handler;
pub mod activity_type_handler;
pub mod default_account_handler;
pub mod journal_attachment_handler;
pub mod expense_receipt_handler;
pub mod annual_report_handler;
pub mod contact_relationship_handler;
pub mod rate_function_handler;
pub mod project_member_handler;
pub mod project_item_handler;
pub mod project_milestone_handler;
pub mod project_document_handler;
pub mod timesheet_handler;
pub mod project_activity_type_handler;
pub mod fixed_asset_handler;
pub mod employee_handler;
pub mod employee_leave_handler;
pub mod payroll_correction_handler;
pub mod payroll_settings_handler;
pub mod my_payslip_handler;
pub mod payroll_run_handler;
pub mod thirteenth_accrual_handler;
pub mod salary_certificate_handler;
pub mod payout_handler;
pub mod project_sub_status_handler;
pub mod setup_handler;
pub mod contact_vat_handler;

/// The exchange rate a document was booked at.
async fn booked_rate(
    db: &sea_orm::DatabaseConnection,
    entry_id: Option<&str>,
) -> Result<Option<rust_decimal::Decimal>, konto_common::error::AppError> {
    Ok(match entry_id {
        Some(id) => konto_core::services::journal_service::JournalService::get_by_id(db, id).await?.0.exchange_rate,
        None => None,
    })
}
