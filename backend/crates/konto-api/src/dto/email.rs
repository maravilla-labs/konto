use konto_core::services::email_service::HIDDEN;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EmailSettingsResponse {
    pub id: String,
    /// `smtp`, `resend` or `brevo`.
    pub provider: String,
    pub smtp_host: String,
    pub smtp_port: i32,
    pub smtp_username: String,
    pub smtp_password: String,
    pub smtp_encryption: String,
    pub from_email: String,
    pub from_name: String,
    pub reply_to_email: Option<String>,
    pub bcc_email: Option<String>,
    pub is_active: bool,
}

impl From<konto_db::entities::email_setting::Model> for EmailSettingsResponse {
    fn from(m: konto_db::entities::email_setting::Model) -> Self {
        Self {
            id: m.id,
            provider: m.provider,
            smtp_host: m.smtp_host,
            smtp_port: m.smtp_port,
            smtp_username: m.smtp_username,
            smtp_password: if m.smtp_password.is_empty() {
                String::new()
            } else {
                HIDDEN.to_string()
            },
            smtp_encryption: m.smtp_encryption,
            from_email: m.from_email,
            from_name: m.from_name,
            reply_to_email: m.reply_to_email,
            bcc_email: m.bcc_email,
            is_active: m.is_active,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateEmailSettingsRequest {
    /// `smtp`, `resend` or `brevo`. The server is only used with `smtp`; for
    /// the others `smtp_password` is the API key.
    #[serde(default = "smtp")]
    pub provider: String,
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default)]
    pub smtp_port: i32,
    #[serde(default)]
    pub smtp_username: String,
    pub smtp_password: Option<String>,
    #[serde(default)]
    pub smtp_encryption: String,
    pub from_email: String,
    pub from_name: String,
    pub reply_to_email: Option<String>,
    pub bcc_email: Option<String>,
    #[serde(default)]
    pub is_active: bool,
}

fn smtp() -> String {
    "smtp".into()
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestEmailRequest {
    pub to_email: Option<String>,
    /// Tries the stored settings even if they are not switched on.
    #[serde(default)]
    pub own: bool,
}

/// Nothing about the server itself, see `provided_mail`.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProvidedEmailResponse {
    pub from_name: String,
    pub from_email: String,
    pub reply_to_email: Option<String>,
}
