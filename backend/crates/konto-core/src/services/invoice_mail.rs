//! The email an invoice goes out with, for the customer and for a test.

use konto_common::error::AppError;
use sea_orm::DatabaseConnection;

use super::invoice_service::InvoiceService;
use super::pdf_common::{company_money, currency_of, date};

pub struct InvoiceMail {
    pub subject: String,
    pub body: String,
    pub filename: String,
    pub language: String,
}

pub async fn compose(db: &DatabaseConnection, id: &str) -> Result<InvoiceMail, AppError> {
    let detail = InvoiceService::get_by_id(db, id).await?;
    let contact_email = detail.contact_email.unwrap_or_default();
    let invoice_number = detail.invoice.invoice_number.as_deref().unwrap_or("DRAFT");

    // Build template variables
    let settings = super::settings_service::SettingsService::get_or_create(db).await?;
    let company_name = settings.trade_name.clone().unwrap_or_else(|| settings.legal_name.clone());

    let template_language = super::language::normalize_or_default(
        detail
            .invoice
            .language
            .as_deref()
            .or(detail.contact_language.as_deref()),
        &settings.ui_language,
    );

    let mut vars = std::collections::HashMap::new();
    vars.insert("company_name".into(), company_name);
    vars.insert("contact_name".into(), detail.contact_name.unwrap_or_default());
    vars.insert("contact_email".into(), contact_email.clone());
    vars.insert("invoice_number".into(), invoice_number.to_string());
    vars.insert("amount".into(), company_money(&settings, detail.invoice.total));
    vars.insert("currency".into(), currency_of(db, detail.invoice.currency_id.as_deref()).await?.code);
    vars.insert("due_date".into(), date(detail.invoice.due_date));
    vars.insert("today".into(), date(chrono::Local::now().date_naive()));
    vars.insert("invoice_date".into(), date(detail.invoice.issue_date));

    // Try to render from email template; fall back to hardcoded
    let (subject, body) = match super::email_template_service::EmailTemplateService::render(
        db, "invoice_send", &template_language, &vars,
    ).await {
        Ok(rendered) => rendered,
        Err(_) => {
            let (s, b) = match template_language.as_str() {
                "de" => (
                    format!("Rechnung {invoice_number}"),
                    format!(
                        "Guten Tag,\n\nim Anhang finden Sie die Rechnung {invoice_number}.\n\nFreundliche Gruesse"
                    ),
                ),
                "fr" => (
                    format!("Facture {invoice_number}"),
                    format!(
                        "Bonjour,\n\nVeuillez trouver en piece jointe la facture {invoice_number}.\n\nCordialement"
                    ),
                ),
                "it" => (
                    format!("Fattura {invoice_number}"),
                    format!(
                        "Buongiorno,\n\nIn allegato trova la fattura {invoice_number}.\n\nCordiali saluti"
                    ),
                ),
                _ => (
                    format!("Invoice {invoice_number}"),
                    format!(
                        "Dear Customer,\n\nPlease find attached invoice {invoice_number}.\n\nBest regards"
                    ),
                ),
            };
            (s, b)
        }
    };

    Ok(InvoiceMail { subject, body, filename: format!("{invoice_number}.pdf"), language: template_language })
}
