//! What emails are sent with, and why one may not have been sent.

use konto_common::error::AppError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Smtp,
    Resend,
    Brevo,
}

impl Provider {
    pub fn parse(name: &str) -> Result<Self, AppError> {
        match name {
            "smtp" => Ok(Self::Smtp),
            "resend" => Ok(Self::Resend),
            "brevo" => Ok(Self::Brevo),
            _ => Err(AppError::BadRequest("Unknown email provider".into())),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Smtp => "smtp",
            Self::Resend => "resend",
            Self::Brevo => "brevo",
        }
    }
}

pub struct Email<'a> {
    pub to: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    /// File name and content.
    pub attachments: &'a [(&'a str, &'a [u8])],
}

/// Told to the user instead of the raw answer, which may repeat the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Key,
    SmtpKey,
    SecretNeeded,
    Address,
    Account,
    Sender,
    Quota,
    Busy,
    TooLarge,
    Refused,
    Encryption,
    Host,
    Unreachable,
    /// The email may have been sent.
    Unclear,
}

impl Problem {
    pub fn code(self) -> &'static str {
        match self {
            Self::Key => "mail_key",
            Self::SmtpKey => "mail_smtp_key",
            Self::SecretNeeded => "mail_secret_needed",
            Self::Address => "mail_address",
            Self::Account => "mail_account",
            Self::Sender => "mail_sender",
            Self::Quota => "mail_quota",
            Self::Busy => "mail_busy",
            Self::TooLarge => "mail_too_large",
            Self::Refused => "mail_refused",
            Self::Encryption => "mail_encryption",
            Self::Host => "mail_host",
            Self::Unreachable => "mail_unreachable",
            Self::Unclear => "mail_unclear",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Key => "The API key or password for sending emails was not accepted.",
            Self::SmtpKey => "This is Brevo's SMTP key. An API key is needed.",
            Self::SecretNeeded => "Please enter the key or password again, because the provider, server or encryption has changed.",
            Self::Address => "Brevo blocks unknown IP addresses, and this one is not on the account's list.",
            Self::Account => "The account at the email provider may not send emails yet, or no longer.",
            Self::Sender => "The email provider does not know the sender. Its domain must be verified there first.",
            Self::Quota => "The sending limit at the email provider is reached.",
            Self::Busy => "The email provider takes no more emails at the moment. Nothing was sent. Please try again later.",
            Self::TooLarge => "The attachments are too large for the email provider. Nothing was sent.",
            Self::Refused => "The email was refused. Please check the sender and the recipient.",
            Self::Encryption => "No secure connection to the mail server. Please check host, port and encryption.",
            Self::Host => "This mail server cannot be used here. It needs a public address and port 25, 465, 587, 2465, 2525 or 2587.",
            Self::Unreachable => "The email provider cannot be reached. Nothing was sent.",
            Self::Unclear => "The email provider did not confirm the email. It may have been sent; please check before sending it again.",
        }
    }
}

impl From<Problem> for AppError {
    fn from(problem: Problem) -> Self {
        AppError::Refused { code: problem.code(), message: problem.message().into() }
    }
}
