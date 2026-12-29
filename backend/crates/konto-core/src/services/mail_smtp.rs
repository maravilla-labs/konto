//! Sends through any mail server.

use std::time::Duration;

use konto_common::error::AppError;
use konto_db::entities::email_setting;
use lettre::message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::transport::smtp::Error;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use super::mail_host;
use super::mail_provider::{Email, Problem};

/// For the whole conversation, attachments included.
const TIMEOUT: Duration = Duration::from_secs(120);

/// `own`: the user chose the server, so it may have to be a public one.
pub async fn send(settings: &email_setting::Model, email: &Email<'_>, own: bool) -> Result<(), AppError> {
    let message = message(settings, email)?;
    let transport = transport(settings, own).await?;
    match tokio::time::timeout(TIMEOUT, transport.send(message)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(problem(&e).into()),
        Err(_) => Err(Problem::Unclear.into()),
    }
}

pub fn sender(settings: &email_setting::Model) -> Result<Mailbox, AppError> {
    let address = settings
        .from_email
        .trim()
        .parse()
        .map_err(|e| AppError::BadRequest(format!("Invalid from address: {e}")))?;
    // Quotes names with a comma, such as "Example, Sons & Co.".
    Ok(Mailbox::new(Some(settings.from_name.clone()), address))
}

pub fn mailbox(address: &str, what: &str) -> Result<Mailbox, AppError> {
    address.trim().parse().map_err(|e| AppError::BadRequest(format!("Invalid {what}: {e}")))
}

fn message(settings: &email_setting::Model, email: &Email<'_>) -> Result<Message, AppError> {
    let failed = |e| AppError::Internal(format!("Failed to build email: {e}"));
    let mut builder = Message::builder()
        .from(sender(settings)?)
        .to(mailbox(email.to, "to address")?)
        .subject(email.subject);
    if let Some(reply_to) = settings.reply_to_email.as_ref().filter(|r| !r.is_empty()) {
        builder = builder.reply_to(mailbox(reply_to, "reply-to")?);
    }
    if let Some(bcc) = settings.bcc_email.as_ref().filter(|b| !b.is_empty()) {
        builder = builder.bcc(mailbox(bcc, "BCC")?);
    }
    if email.attachments.is_empty() {
        return builder.body(email.body.to_string()).map_err(failed);
    }

    let text = SinglePart::builder().content_type(ContentType::TEXT_PLAIN).body(email.body.to_string());
    let mut parts = MultiPart::mixed().singlepart(text);
    for (name, data) in email.attachments {
        let kind = if name.ends_with(".pdf") { "application/pdf" } else { "application/octet-stream" };
        let kind = ContentType::parse(kind)
            .map_err(|e| AppError::Internal(format!("Invalid content type: {e}")))?;
        parts = parts.singlepart(Attachment::new(name.to_string()).body(data.to_vec(), kind));
    }
    builder.multipart(parts).map_err(failed)
}

async fn transport(
    settings: &email_setting::Model,
    own: bool,
) -> Result<AsyncSmtpTransport<Tokio1Executor>, AppError> {
    let host = settings.smtp_host.trim();
    let port = u16::try_from(settings.smtp_port).map_err(|_| Problem::Unreachable)?;
    let address = if own { mail_host::checked(host, port).await? } else { None };
    let server = address.map_or_else(|| host.to_string(), |ip| ip.to_string());
    // The certificate must fit the name, whatever address is used.
    let tls = TlsParameters::new(host.to_string()).map_err(|_| Problem::Encryption)?;
    let tls = match settings.smtp_encryption.as_str() {
        "ssl" | "tls" => Tls::Wrapper(tls),
        "none" if may_be_open(settings, mail_host::is_only_public()) => Tls::Opportunistic(tls),
        _ => Tls::Required(tls),
    };
    let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(server)
        .port(port)
        .tls(tls)
        .timeout(Some(Duration::from_secs(30)));
    if !settings.smtp_username.is_empty() {
        let (user, password) = (settings.smtp_username.clone(), settings.smtp_password.clone());
        builder = builder.credentials(Credentials::new(user, password));
    }
    Ok(builder.build())
}

/// Some servers in the own network know no encryption. Somebody in between can
/// pretend the same, so a password never depends on what the server says.
fn may_be_open(settings: &email_setting::Model, only_public: bool) -> bool {
    settings.smtp_username.is_empty() && !only_public
}

fn problem(error: &Error) -> Problem {
    // Only for telling errors apart; it may repeat what the server said.
    let text = error.to_string();
    let code = error.status().map(u16::from);
    let problem = match code {
        Some(530 | 534 | 535 | 538) => Problem::Key,
        Some(523 | 552) => Problem::TooLarge,
        Some(400..=499) => Problem::Busy,
        Some(_) => Problem::Refused,
        None if text.contains("certificate") || text.contains("STARTTLS") || error.is_tls() => Problem::Encryption,
        None if text.contains("authentication mechanism") => Problem::Key,
        None if text.starts_with("Connection error") => Problem::Unreachable,
        None if error.is_client() => Problem::Refused,
        None => Problem::Unclear,
    };
    tracing::warn!("The mail server did not take an email: {} ({code:?})", problem.code());
    problem
}

#[cfg(test)]
mod tests {
    use super::may_be_open;
    use konto_db::entities::email_setting::Model;

    #[test]
    fn only_a_server_nearby_without_sign_in_may_be_unencrypted() {
        let settings = |user: &str| Model {
            id: String::new(),
            provider: "smtp".into(),
            smtp_host: "mail.example.com".into(),
            smtp_port: 25,
            smtp_username: user.into(),
            smtp_password: String::new(),
            smtp_encryption: "none".into(),
            from_email: String::new(),
            from_name: String::new(),
            reply_to_email: None,
            bcc_email: None,
            is_active: true,
            created_at: Default::default(),
            updated_at: Default::default(),
        };
        assert!(may_be_open(&settings(""), false));
        assert!(!may_be_open(&settings("mailer"), false));
        assert!(!may_be_open(&settings(""), true) && !may_be_open(&settings("mailer"), true));
    }
}
