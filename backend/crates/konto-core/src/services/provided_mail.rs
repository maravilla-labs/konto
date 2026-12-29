//! A mail server that whoever hosts Konto provides, for people who have not set
//! up their own. It is never stored with the books or shown: an administrator
//! could otherwise send its password to a server of their choice.

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::{email_setting, user};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError, RwLock};

use super::settings_service::SettingsService;

#[derive(Clone)]
pub struct ProvidedMail {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub from_email: String,
    /// Follows the company's name, so nobody can pose as the host.
    pub name_suffix: String,
    /// Keeps today's count. Must be out of reach of whoever replaces the books.
    pub count_file: PathBuf,
    /// Emails per day, because everybody shares the reputation of the address.
    pub daily_limit: u32,
}

static PROVIDED: RwLock<Option<ProvidedMail>> = RwLock::new(None);
static COUNTING: Mutex<()> = Mutex::new(());

/// From now on, for this whole program.
pub fn provide(mail: ProvidedMail) {
    *PROVIDED.write().unwrap_or_else(PoisonError::into_inner) = Some(mail);
}

/// Sends in the name of the company; answers go to the company.
pub async fn settings(db: &DatabaseConnection) -> Result<Option<email_setting::Model>, AppError> {
    let provided = PROVIDED.read().unwrap_or_else(PoisonError::into_inner).clone();
    let Some(mail) = provided else { return Ok(None) };
    let company = SettingsService::get_or_create(db).await?;
    let filled = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
    let reply_to = match filled(company.email) {
        Some(email) => Some(email),
        None => first_admin(db).await?,
    };
    let now = Utc::now().naive_utc();
    Ok(Some(email_setting::Model {
        id: String::new(),
        provider: "smtp".into(),
        smtp_host: mail.host,
        smtp_port: mail.port.into(),
        smtp_username: mail.username,
        smtp_password: mail.password,
        smtp_encryption: "starttls".into(),
        from_email: mail.from_email,
        from_name: format!(
            "{} {}",
            filled(company.trade_name).unwrap_or(company.legal_name).trim(),
            mail.name_suffix
        ),
        reply_to_email: reply_to,
        bcc_email: None,
        is_active: true,
        created_at: now,
        updated_at: now,
    }))
}

async fn first_admin(db: &DatabaseConnection) -> Result<Option<String>, AppError> {
    let admin = user::Entity::find()
        .filter(user::Column::RoleId.eq("role-admin"))
        .filter(user::Column::IsActive.eq(true))
        .order_by_asc(user::Column::CreatedAt)
        .one(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(admin.map(|u| u.email))
}

/// Counts one email, or refuses it.
pub fn count() -> Result<(), AppError> {
    let provided = PROVIDED.read().unwrap_or_else(PoisonError::into_inner).clone();
    let Some(mail) = provided else { return Ok(()) };
    let _one_at_a_time = COUNTING.lock().unwrap_or_else(PoisonError::into_inner);
    let failed = |e: std::io::Error| AppError::Internal(format!("Could not count the email: {e}"));
    let today = Utc::now().date_naive();
    let save = |sent: u32| {
        let temp = mail.count_file.with_extension("new");
        std::fs::write(&temp, format!("{today} {sent}"))?;
        std::fs::rename(&temp, &mail.count_file)
    };
    let sent = match std::fs::read_to_string(&mail.count_file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        saved => match parse(&saved.map_err(failed)?) {
            Some((day, sent)) if day == today => sent,
            Some(_) => 0,
            // A damaged count is no reason to start again; tomorrow it is.
            None => {
                save(mail.daily_limit).map_err(failed)?;
                mail.daily_limit
            }
        },
    };
    if sent >= mail.daily_limit {
        return Err(AppError::BadRequest(format!(
            "No more than {} emails a day can be sent from this address. Set up your own mail server for more.",
            mail.daily_limit
        )));
    }
    save(sent + 1).map_err(failed)
}

fn parse(saved: &str) -> Option<(NaiveDate, u32)> {
    let (day, sent) = saved.trim().split_once(' ')?;
    Some((day.parse().ok()?, sent.parse().ok()?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_count_outlives_the_program() {
        let count_file = std::env::temp_dir().join(format!("konto-mails-{}", std::process::id()));
        let today = Utc::now().date_naive();
        provide(ProvidedMail {
            host: String::new(),
            port: 0,
            username: String::new(),
            password: String::new(),
            from_email: String::new(),
            name_suffix: String::new(),
            count_file: count_file.clone(),
            daily_limit: 3,
        });
        std::fs::write(&count_file, format!("{today} 2")).unwrap();
        assert!(count().is_ok());
        assert!(count().is_err());
        for damaged in ["", "2026-", "garbage 1"] {
            std::fs::write(&count_file, damaged).unwrap();
            assert!(count().is_err(), "{damaged}");
        }
        std::fs::write(&count_file, "2020-01-01 3").unwrap();
        assert!(count().is_ok());
        std::fs::remove_file(&count_file).unwrap();
    }
}
