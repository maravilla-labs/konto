//! Emails that tell people about their access. Whoever hosts Konto provides the
//! text, because how people sign in is up to them.

use konto_common::error::AppError;
use konto_db::entities::user;
use sea_orm::DatabaseConnection;
use std::sync::{Arc, PoisonError, RwLock};

use super::email_service::EmailService;
use super::settings_service::SettingsService;

pub struct Invitee {
    pub name: String,
    pub email: String,
    pub language: String,
    pub company: String,
}

pub struct Invitation {
    pub subject: String,
    pub text: String,
}

type Writer = Arc<dyn Fn(&Invitee) -> Invitation + Send + Sync>;

static WRITER: RwLock<Option<Writer>> = RwLock::new(None);

/// From now on, for this whole program.
pub fn provide(writer: impl Fn(&Invitee) -> Invitation + Send + Sync + 'static) {
    *WRITER.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(writer));
}

/// The text is never taken from a request: it would let anybody send anything
/// from the host's address.
pub async fn write(db: &DatabaseConnection, user: &user::Model) -> Result<Invitation, AppError> {
    let writer = WRITER.read().unwrap_or_else(PoisonError::into_inner).clone();
    let writer = writer.ok_or_else(|| AppError::NotFound("There are no invitations here".into()))?;
    if !user.is_active {
        return Err(AppError::BadRequest("This person has no access".into()));
    }
    let company = SettingsService::get_or_create(db).await?;
    let trade_name = company.trade_name.filter(|n| !n.trim().is_empty());
    Ok(writer(&Invitee {
        name: one_line(&user.full_name),
        email: user.email.clone(),
        language: user.language.clone(),
        company: one_line(&trade_name.unwrap_or(company.legal_name)),
    }))
}

pub async fn send(db: &DatabaseConnection, user: &user::Model) -> Result<(), AppError> {
    let invitation = write(db, user).await?;
    EmailService::send_email(db, &user.email, &invitation.subject, &invitation.text, vec![]).await
}

/// Names must not become a message of their own.
fn one_line(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::one_line;

    #[test]
    fn names_stay_names() {
        assert_eq!(one_line(" Tina\r\n\r\nTrustee "), "Tina Trustee");
        assert_eq!(one_line(&"x".repeat(500)).len(), 80);
    }
}
