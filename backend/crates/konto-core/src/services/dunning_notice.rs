//! One payment reminder: the email, the fee and the note that it was sent.

use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::{account, contact, currency, dunning_entry, dunning_level, invoice};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::dunning_repo::DunningRepo;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, EntityTrait, Set};
use uuid::Uuid;

use super::email_service::EmailService;
use super::exchange_rate_service::ExchangeRateService;
use super::invoice_payments::open_amount;
use super::journal_service::{JournalLineInput, JournalService};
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
    let accounts = if fee > Decimal::ZERO { Some(fee_accounts(db).await?) } else { None };
    if send_email {
        send(db, invoice, level).await?;
    }
    let journal_entry_id = match accounts {
        Some((receivable, income)) => {
            let text = format!("Dunning fee L{} for {}", level.level, invoice.invoice_number.as_deref().unwrap_or("?"));
            Some(book_fee(db, invoice, fee, &receivable, &income, &text, user_id).await?)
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
        email_sent: Set(send_email),
        journal_entry_id: Set(journal_entry_id),
        notes: Set(note.map(str::to_string)),
        created_at: Set(now),
    };
    DunningRepo::create_entry(db, entry).await.map_err(db_err)
}

/// Debtors 1100 and the income account for fees: 8590 or 8000 where a chart has
/// them, else 3680 (other revenue) of the standard chart.
async fn fee_accounts(db: &DatabaseConnection) -> Result<(account::Model, account::Model), AppError> {
    let find = async |number| AccountRepo::find_by_number(db, number).await.map_err(db_err);
    let missing = |what: &str| AppError::Validation(format!("The fee cannot be booked: there is no account {what}."));
    let receivable = find(1100).await?.ok_or_else(|| missing("1100"))?;
    for number in [8590, 8000, 3680] {
        if let Some(income) = find(number).await? {
            return Ok((receivable, income));
        }
    }
    Err(missing("3680"))
}

async fn book_fee(
    db: &DatabaseConnection,
    invoice: &invoice::Model,
    fee: Decimal,
    receivable: &account::Model,
    income: &account::Model,
    text: &str,
    user_id: Option<&str>,
) -> Result<String, AppError> {
    let line = |account: &account::Model, debit, credit| JournalLineInput {
        account_id: account.id.clone(),
        debit_amount: debit,
        credit_amount: credit,
        description: Some(text.to_string()),
        vat_rate_id: None,
    };
    let lines = vec![line(receivable, fee, Decimal::ZERO), line(income, Decimal::ZERO, fee)];
    // The fee of a level is in the company's currency, whatever the invoice is in.
    let (entry, _) = JournalService::create(
        db, chrono::Local::now().date_naive(), text, invoice.invoice_number.clone(),
        None, None, user_id.map(str::to_string), lines,
    )
    .await?;
    JournalService::post_entry(db, &entry.id).await?;
    Ok(entry.id)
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
    let currency = match &invoice.currency_id {
        Some(id) => currency::Entity::find_by_id(id).one(db).await.map_err(db_err)?.map(|c| c.code),
        None => None,
    };
    let currency = match currency {
        Some(code) => code,
        None => ExchangeRateService::base_currency(db).await?.code,
    };
    let open = format!("{:.2}", open_amount(db, invoice).await?);
    let settings = SettingsService::get_or_create(db).await?;
    let company = settings.trade_name.as_deref().unwrap_or(&settings.legal_name);
    let fill = |template: &str| {
        render(template, &[
            ("company_name", company),
            ("contact_name", &contact.name1),
            ("invoice_number", invoice.invoice_number.as_deref().unwrap_or("—")),
            ("due_date", &invoice.due_date.to_string()),
        ], &currency, &open)
    };
    EmailService::send_email(db, email, &fill(&level.subject_template), &fill(&level.body_template), vec![]).await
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
