//! An invoice or reminder email sent to the user to look at. It goes to one
//! address, without copies, and changes nothing.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use konto_common::error::AppError;
use konto_db::entities::{dunning_level, invoice};
use sea_orm::{DatabaseConnection, EntityTrait};

use super::email_service::EmailService;
use super::issued_document_service::{self, Document};
use super::{dunning_notice, invoice_mail};

/// Per user: tests in an hour, and different addresses in a day.
const PER_HOUR: usize = 10;
const ADDRESSES_PER_DAY: usize = 3;

static SENT: Mutex<Option<HashMap<String, Vec<(Instant, String)>>>> = Mutex::new(None);

fn refused(code: &'static str, message: &str) -> AppError {
    AppError::Refused { code, message: message.into() }
}

/// Exactly one plain address.
pub fn address(to: &str) -> Result<&str, AppError> {
    let to = to.trim();
    let plain = !to.chars().any(|c| c.is_whitespace() || c.is_control() || ",;<>\"()".contains(c));
    match to.split_once('@') {
        Some((name, host)) if plain && !name.is_empty() && !host.is_empty() && !host.contains('@') => Ok(to),
        _ => Err(refused("mail_test_address", "Give one email address")),
    }
}

fn take(user: &str, to: &str) -> Result<(), AppError> {
    let mut all = SENT.lock().unwrap_or_else(PoisonError::into_inner);
    let sent = all.get_or_insert_with(HashMap::new).entry(user.to_string()).or_default();
    sent.retain(|(at, _)| at.elapsed() < Duration::from_secs(24 * 3600));
    let hour = sent.iter().filter(|(at, _)| at.elapsed() < Duration::from_secs(3600)).count();
    let to = to.to_lowercase();
    let mut others: Vec<&str> = sent.iter().map(|(_, a)| a.as_str()).filter(|a| *a != to).collect();
    others.sort_unstable();
    others.dedup();
    if hour >= PER_HOUR || others.len() >= ADDRESSES_PER_DAY {
        return Err(refused("mail_test_limit", "Too many test emails. Try again later."));
    }
    sent.push((Instant::now(), to));
    Ok(())
}

fn marked(language: &str, subject: &str, body: &str) -> (String, String) {
    let note = match language.get(..2).unwrap_or("en") {
        "de" => "TEST - diese E-Mail ging nicht an den Kunden.",
        "fr" => "TEST - cet e-mail n'a pas été envoyé au client.",
        "it" => "TEST - questa e-mail non è stata inviata al cliente.",
        _ => "TEST - this email was not sent to the customer.",
    };
    (format!("[TEST] {subject}"), format!("{note}\n\n{body}"))
}

/// The invoice email, or with `level_id` the reminder of that level.
pub async fn send(
    db: &DatabaseConnection,
    invoice_id: &str,
    level_id: Option<&str>,
    to: &str,
    user_id: &str,
) -> Result<(), AppError> {
    let to = address(to)?;
    let db_err = |e: sea_orm::DbErr| AppError::Database(e.to_string());
    let invoice = invoice::Entity::find_by_id(invoice_id)
        .one(db)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::NotFound("Invoice not found".into()))?;
    let mail = invoice_mail::compose(db, invoice_id).await?;
    let (subject, body, pdf) = match level_id {
        Some(level_id) => {
            if invoice.status == "draft" {
                return Err(AppError::BadRequest("A draft invoice has no reminder".into()));
            }
            let level = dunning_level::Entity::find_by_id(level_id)
                .one(db)
                .await
                .map_err(db_err)?
                .ok_or_else(|| AppError::NotFound("Reminder level not found".into()))?;
            let (subject, body) = dunning_notice::compose(db, &invoice, &level).await?;
            (subject, body, None)
        }
        None => {
            let pdf = issued_document_service::pdf_unkept(db, Document::Invoice, invoice_id).await?;
            (mail.subject, mail.body, Some(pdf))
        }
    };
    take(user_id, to)?;
    let (subject, body) = marked(&mail.language, &subject, &body);
    let attachments = pdf.iter().map(|pdf| (mail.filename.as_str(), pdf.as_slice())).collect();
    EmailService::send_without_copy(db, to, &subject, &body, attachments).await
}

#[cfg(test)]
mod tests {
    use super::{address, marked, take};

    #[test]
    fn one_address_at_a_limited_rate() {
        assert_eq!(address(" me@example.com ").ok(), Some("me@example.com"));
        for bad in ["", "me", "a@example.com,b@example.com", "a@example.com b@example.com", "Me <a@example.com>", "a@b@c"] {
            assert!(address(bad).is_err(), "{bad}");
        }
        for to in ["a@example.com", "b@example.com", "c@example.com"] {
            take("rate-user", to).unwrap_or_default();
        }
        assert!(take("rate-user", "d@example.com").is_err(), "no fourth address");
        for _ in 0..7 {
            assert!(take("rate-user", "A@example.com").is_ok());
        }
        assert!(take("rate-user", "a@example.com").is_err(), "ten an hour");
        assert_eq!(marked("de-CH", "Rechnung 1", "Hallo").0, "[TEST] Rechnung 1");
    }
}
