//! What each role may do. Which route belongs to which area is declared in
//! `konto-server/src/access.rs`.

use konto_common::enums::UserRole;
use konto_common::error::AppError;

use super::jwt::Claims;

/// A part of the application with one common access rule. Admins may do
/// everything; employees (`UserRole::User`) only reach `Own`, plus the routes
/// listed for them one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// No login.
    Public,
    /// The caller's own profile; every role.
    Own,
    /// Accounting, invoicing, contacts, projects, time: accountants read and
    /// write, auditors read.
    Books,
    /// Admins write, accountants and auditors read.
    AdminManaged,
    /// Personnel files and the audit log: admins write, auditors read.
    Restricted,
    /// Users, roles, email credentials.
    AdminOnly,
}

impl Area {
    pub fn allows(self, role: UserRole, read: bool) -> bool {
        match (self, role) {
            (Area::Public | Area::Own, _) | (_, UserRole::Admin) => true,
            (Area::Books, UserRole::Accountant) => true,
            (Area::Books | Area::Restricted, UserRole::Auditor) => read,
            (Area::AdminManaged, UserRole::Accountant | UserRole::Auditor) => read,
            _ => false,
        }
    }
}

impl Claims {
    /// `Some(user id)` when the caller may only see records of their own.
    pub fn own_records_only(&self) -> Option<&str> {
        (self.role == UserRole::User).then_some(self.sub.as_str())
    }

    /// Refuse a record that is not the caller's, for roles limited to their
    /// own. Answers exactly like a missing record (`what` is its name in that
    /// message), so it does not reveal which ids exist.
    pub fn require_own(&self, owner: Option<&str>, what: &str) -> Result<(), AppError> {
        match self.own_records_only() {
            Some(user) if owner != Some(user) => {
                Err(AppError::NotFound(format!("{what} not found")))
            }
            _ => Ok(()),
        }
    }
}
