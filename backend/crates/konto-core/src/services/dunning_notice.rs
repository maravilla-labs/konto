//! One payment reminder: the email, the fee and the note that it was sent.

use super::chart_service::ChartKind;
use super::pdf_common::company_money;
use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::{contact, currency, dunning_entry, dunning_level, invoice};
use konto_db::repository::dunning_repo::DunningRepo;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, EntityTrait, Set};
use uuid::Uuid;

use super::email_service::EmailService;
use super::exchange_rate_service::ExchangeRateService;
use super::invoice_payments::open_amount;
use super::reminder_fee;
use super::invoice_balance::balance;
use super::settings_service::SettingsService;

fn db_err(e: sea_orm::DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Sends first: a reminder that did not leave books no fee and counts for nothing,
/// so it is tried again.
pub(super) async fn remind(
    db: &DatabaseConnection,
    invoice: &invoice::Model,
    level: &dunning_level::Model,
    send_email: bool,
    user_id: Option<&str>,
    note: Option<&str>,
) -> Result<dunning_entry::Model, AppError> {
    let fee = level.fee_amount;
    // Before anything is sent: the fee must be bookable.
    let accounts = if fee > Decimal::ZERO { Some(reminder_fee::accounts(db).await?) } else { None };
    if send_email {
        send(db, invoice, level).await?;
    }
    let journal_entry_id = match accounts {
        Some(accounts) => {
            let text = format!("Dunning fee L{} for {}", level.level, invoice.invoice_number.as_deref().unwrap_or("?"));
            Some(reminder_fee::book(db, invoice, fee, &accounts, &text, user_id).await?)
        }
        None => None,
    };
    let now = Utc::now().naive_utc();
    let entry = dunning_entry::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        invoice_id: Set(invoice.id.clone()),
        dunning_level_id: Set(level.id.clone()),
        sent_at: Set(now),
        fee_amount: Set(fee),
        waived_amount: Set(Decimal::ZERO),
        email_sent: Set(send_email),
        journal_entry_id: Set(journal_entry_id),
        fee_check: Set(None),
        notes: Set(note.map(str::to_string)),
        created_at: Set(now),
    };
    DunningRepo::create_entry(db, entry).await.map_err(db_err)
}

async fn send(db: &DatabaseConnection, invoice: &invoice::Model, level: &dunning_level::Model) -> Result<(), AppError> {
    let contact = contact::Entity::find_by_id(&invoice.contact_id)
        .one(db)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    let email = contact.email.as_deref().unwrap_or_default();
    if email.is_empty() {
        return Err(AppError::Refused { code: "mail_no_address", message: "The contact has no email address".into() });
    }
    let (subject, body) = compose(db, invoice, level).await?;
    EmailService::send_email(db, email, &subject, &body, vec![]).await
}

/// Subject and text of the reminder of this level.
pub(super) async fn compose(
    db: &DatabaseConnection,
    invoice: &invoice::Model,
    level: &dunning_level::Model,
) -> Result<(String, String), AppError> {
    let contact = contact::Entity::find_by_id(&invoice.contact_id)
        .one(db)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    let currency = match &invoice.currency_id {
        Some(id) => currency::Entity::find_by_id(id).one(db).await.map_err(db_err)?.map(|c| c.code),
        None => None,
    };
    let currency = match currency {
        Some(code) => code,
        None => ExchangeRateService::base_currency(db).await?.code,
    };
    let owed = open_amount(db, invoice).await?;
    let settings = SettingsService::get_or_create(db).await?;
    let german = ChartKind::parse(&settings.chart).is_some_and(ChartKind::is_german);
    let open = if german { company_money(&settings, owed) } else { format!("{owed:.2}") };
    let company = settings.trade_name.as_deref().unwrap_or(&settings.legal_name);
    let fill = |template: &str| {
        render(template, &[
            ("company_name", company),
            ("contact_name", &contact.name1),
            ("invoice_number", invoice.invoice_number.as_deref().unwrap_or("—")),
            ("due_date", &invoice.due_date.to_string()),
        ], &currency, &open)
    };
    let mut body = fill(&level.body_template);
    // What this level charges and what earlier ones left open: without it the
    // customer does not learn about the fee and pays too little.
    let fee = balance(db, invoice).await?.fee_open + level.fee_amount;
    if fee > Decimal::ZERO {
        let base = ExchangeRateService::base_currency(db).await?.code;
        let language = invoice.language.as_deref().or(contact.language.as_deref()).unwrap_or(&settings.ui_language);
        body.push_str(&amounts(language, (&currency, owed), (&base, fee)));
    }
    Ok((fill(&level.subject_template), body))
}

/// Open invoice amount, fee and, in one currency, what both make together.
fn amounts(language: &str, open: (&str, Decimal), fee: (&str, Decimal)) -> String {
    let [invoice, reminder, total] = match language.get(..2).unwrap_or("en") {
        "de" => ["Offener Rechnungsbetrag", "Mahngebühr", "Zu zahlen insgesamt"],
        "fr" => ["Montant encore dû de la facture", "Frais de rappel", "Total à payer"],
        "it" => ["Importo ancora dovuto della fattura", "Spese di richiamo", "Totale da pagare"],
        _ => ["Open invoice amount", "Reminder fee", "Total to pay"],
    };
    let mut text = format!("\n\n{invoice}: {} {:.2}\n{reminder}: {} {:.2}", open.0, open.1, fee.0, fee.1);
    if open.0 == fee.0 {
        text.push_str(&format!("\n{total}: {} {:.2}", open.0, open.1 + fee.1));
    }
    text
}

/// `{{amount}}` is what is still open. It carries the currency, unless the
/// template names it itself.
fn render(template: &str, values: &[(&str, &str)], currency: &str, open: &str) -> String {
    let named = template.contains("{{currency}}") || template.contains(&format!("{currency} {{{{amount}}}}"));
    let amount = if named { open.to_string() } else { format!("{currency} {open}") };
    let mut text = template.replace("{{amount}}", &amount).replace("{{currency}}", currency);
    for (name, value) in values {
        text = text.replace(&format!("{{{{{name}}}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn the_amount_names_its_currency_once() {
        let amount = |template| render(template, &[], "EUR", "40.00");
        assert_eq!(amount("for {{amount}}"), "for EUR 40.00");
        assert_eq!(amount("for EUR {{amount}}"), "for EUR 40.00");
        assert_eq!(amount("for {{amount}} {{currency}}"), "for 40.00 EUR");
    }
}
