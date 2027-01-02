use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::email_setting;
use konto_db::repository::email_settings_repo::EmailSettingsRepo;
use sea_orm::{DatabaseConnection, Set};
use uuid::Uuid;

use super::mail_provider::{Email, Problem, Provider};
use super::{mail_http, mail_smtp, provided_mail};

/// Shown instead of a stored key or password. Sent back, it means "unchanged".
pub const HIDDEN: &str = "********";

pub struct EmailService;

/// What an administrator entered. The server is only used with SMTP; for the
/// others `smtp_password` is the API key.
pub struct NewSettings {
    pub provider: String,
    pub smtp_host: String,
    pub smtp_port: i32,
    pub smtp_username: String,
    pub smtp_password: Option<String>,
    pub smtp_encryption: String,
    pub from_email: String,
    pub from_name: String,
    pub reply_to_email: Option<String>,
    pub bcc_email: Option<String>,
    pub is_active: bool,
}

impl EmailService {
    pub async fn get_settings(
        db: &DatabaseConnection,
    ) -> Result<Option<email_setting::Model>, AppError> {
        EmailSettingsRepo::find_first(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn update_settings(
        db: &DatabaseConnection,
        mut new: NewSettings,
    ) -> Result<email_setting::Model, AppError> {
        let provider = Provider::parse(&new.provider)?;
        if provider != Provider::Smtp {
            (new.smtp_host, new.smtp_username) = Default::default();
            (new.smtp_port, new.smtp_encryption) = (587, "starttls".into());
        }
        let existing = Self::get_settings(db).await?;
        let secret = secret(provider, &new, existing.as_ref())?;

        let now = Utc::now().naive_utc();
        let model = email_setting::ActiveModel {
            id: Set(existing.as_ref().map_or_else(|| Uuid::new_v4().to_string(), |e| e.id.clone())),
            provider: Set(provider.as_str().into()),
            smtp_host: Set(new.smtp_host.trim().into()),
            smtp_port: Set(new.smtp_port),
            smtp_username: Set(new.smtp_username),
            smtp_password: Set(secret),
            smtp_encryption: Set(new.smtp_encryption),
            from_email: Set(new.from_email.trim().into()),
            from_name: Set(new.from_name),
            reply_to_email: Set(new.reply_to_email),
            bcc_email: Set(new.bcc_email),
            is_active: Set(new.is_active),
            created_at: Set(existing.map_or(now, |e| e.created_at)),
            updated_at: Set(now),
        };

        EmailSettingsRepo::upsert(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// Goes to whoever gets the answers to other emails, and says who that is.
    /// `own`: tries the user's own settings, even before they are switched on.
    pub async fn send_test_email(
        db: &DatabaseConnection,
        to: Option<&str>,
        own: bool,
    ) -> Result<String, AppError> {
        let (settings, own) = match Self::get_settings(db).await?.filter(|_| own) {
            Some(settings) => (settings, true),
            None => Self::sender(db).await?,
        };
        let to = to.or(settings.reply_to_email.as_deref()).filter(|t| !t.is_empty());
        let to = to.unwrap_or(&settings.from_email).to_string();
        if own && Provider::parse(&settings.provider)? == Provider::Brevo {
            mail_http::check_sender(&settings).await?;
        }
        let body = "This is a test email from Maravilla Konto.";
        let email = Email { to: &to, subject: "Maravilla Konto", body, attachments: &[] };
        Self::deliver(&settings, &email, own).await?;
        Ok(to)
    }

    /// The person's own settings (`true`), else the server the host provides.
    async fn sender(db: &DatabaseConnection) -> Result<(email_setting::Model, bool), AppError> {
        let own = Self::get_settings(db).await?;
        if let Some(own) = own.as_ref().filter(|s| s.is_active) {
            return Ok((own.clone(), true));
        }
        if let Some(settings) = provided_mail::settings(db).await? {
            provided_mail::count()?;
            return Ok((settings, false));
        }
        Err(AppError::BadRequest(match own {
            Some(_) => "Email is not active".into(),
            None => "Email not configured".into(),
        }))
    }

    pub async fn send_email(
        db: &DatabaseConnection,
        to: &str,
        subject: &str,
        body: &str,
        attachments: Vec<(&str, &[u8])>,
    ) -> Result<(), AppError> {
        let (settings, own) = Self::sender(db).await?;
        let email = Email { to, subject, body, attachments: &attachments };
        Self::deliver(&settings, &email, own).await
    }

    /// Like `send_email`, to this one address: no blind copy goes anywhere.
    pub async fn send_without_copy(
        db: &DatabaseConnection,
        to: &str,
        subject: &str,
        body: &str,
        attachments: Vec<(&str, &[u8])>,
    ) -> Result<(), AppError> {
        let (mut settings, own) = Self::sender(db).await?;
        settings.bcc_email = None;
        let email = Email { to, subject, body, attachments: &attachments };
        Self::deliver(&settings, &email, own).await
    }

    async fn deliver(settings: &email_setting::Model, email: &Email<'_>, own: bool) -> Result<(), AppError> {
        match Provider::parse(&settings.provider)? {
            Provider::Smtp => mail_smtp::send(settings, email, own).await.map_err(|e| match e {
                // Nothing the user could change about the host's server.
                AppError::Refused { code: "mail_key" | "mail_encryption" | "mail_unreachable", message } if !own => {
                    AppError::Internal(message)
                }
                e => e,
            }),
            provider => mail_http::send(settings, provider, email).await,
        }
    }
}

/// The new key or password, or the stored one if it still goes to the same
/// place and no less protected.
fn secret(
    provider: Provider,
    new: &NewSettings,
    old: Option<&email_setting::Model>,
) -> Result<String, AppError> {
    let http = provider != Provider::Smtp;
    let entered = new.smtp_password.as_deref().filter(|p| !p.is_empty() && *p != HIDDEN);
    // Copied keys often come with a space or line break.
    if let Some(entered) = entered.map(|p| if http { p.trim() } else { p }) {
        if provider == Provider::Brevo && entered.starts_with("xsmtpsib-") {
            return Err(Problem::SmtpKey.into());
        }
        return Ok(entered.into());
    }
    if !http && new.smtp_username.is_empty() {
        return Ok(String::new());
    }
    let weaker = |old: &email_setting::Model| new.smtp_encryption == "none" && old.smtp_encryption != "none";
    match old.filter(|old| !old.smtp_password.is_empty()) {
        None if http => Err(Problem::SecretNeeded.into()),
        None => Ok(String::new()),
        Some(old) if old.provider == provider.as_str()
            && !weaker(old)
            && old.smtp_host.eq_ignore_ascii_case(new.smtp_host.trim()) => Ok(old.smtp_password.clone()),
        Some(_) => Err(Problem::SecretNeeded.into()),
    }
}
