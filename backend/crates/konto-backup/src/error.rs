use konto_crypto::CryptoError;
use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("wrong backup password")]
    WrongPassword,
    #[error("the backup password is too short")]
    PasswordTooShort,
    #[error("this file is not a Konto backup")]
    NotABackup,
    #[error("the backup is damaged or incomplete: {0}")]
    Damaged(String),
    #[error("the backup was made by a newer version of Konto")]
    TooNew,
    #[error("choose a location outside the application's own data folder")]
    BadLocation,
    #[error("a restore is already waiting for a restart")]
    Pending,
    #[error("database error: {0}")]
    Database(String),
    #[error("encryption error: {0}")]
    Crypto(CryptoError),
    #[error("file error: {0}")]
    Io(io::Error),
}

pub type Result<T> = std::result::Result<T, BackupError>;

impl BackupError {
    /// Stable identifier the user interface translates.
    pub fn code(&self) -> &'static str {
        match self {
            Self::WrongPassword => "wrong_password",
            Self::PasswordTooShort => "password_too_short",
            Self::NotABackup => "not_a_backup",
            Self::Damaged(_) => "damaged",
            Self::TooNew => "too_new",
            Self::BadLocation => "bad_location",
            Self::Pending => "pending",
            Self::Database(_) => "database",
            Self::Crypto(_) => "crypto",
            Self::Io(_) => "io",
        }
    }

    pub(crate) fn db(e: impl std::fmt::Display) -> Self {
        Self::Database(e.to_string())
    }
}

impl From<io::Error> for BackupError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            // What the encrypted stream reports for altered or missing data.
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => Self::Damaged(e.to_string()),
            _ => Self::Io(e),
        }
    }
}

impl From<CryptoError> for BackupError {
    fn from(e: CryptoError) -> Self {
        match e {
            CryptoError::InvalidPassword => Self::WrongPassword,
            CryptoError::Io(e) => Self::Io(e),
            other => Self::Crypto(other),
        }
    }
}
