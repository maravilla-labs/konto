use konto_common::enums::{ExpenseStatus, InvoiceStatus};
use konto_common::error::AppError;
use konto_db::entities::{default_account, expense, invoice};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::default_account_repo::DefaultAccountRepo;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, DbErr, EntityTrait, PaginatorTrait, QueryFilter, Set};

use super::account_role::AccountRole;

pub struct DefaultAccountService;

impl DefaultAccountService {
    pub async fn list(
        db: &DatabaseConnection,
    ) -> Result<Vec<default_account::Model>, AppError> {
        DefaultAccountRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn get_by_key(
        db: &impl ConnectionTrait,
        key: &str,
    ) -> Result<Option<default_account::Model>, AppError> {
        DefaultAccountRepo::find_by_key(db, key)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// The setting, if it may be changed to this account.
    async fn checked(
        db: &DatabaseConnection,
        key: &str,
        account_id: Option<&str>,
    ) -> Result<default_account::Model, AppError> {
        let existing = DefaultAccountRepo::find_by_key(db, key)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| {
                AppError::NotFound(format!("Default account setting '{key}' not found"))
            })?;

        if existing.account_id.as_deref() != account_id
            && let Some(role) = AccountRole::from_key(key)
        {
            Self::check_change(db, role, account_id).await?;
        }
        Ok(existing)
    }

    pub async fn update(
        db: &DatabaseConnection,
        key: &str,
        account_id: Option<String>,
    ) -> Result<default_account::Model, AppError> {
        let existing = Self::checked(db, key, account_id.as_deref()).await?;
        let mut model: default_account::ActiveModel = existing.into();
        model.account_id = Set(account_id);

        DefaultAccountRepo::update(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// Payments clear the account a document was booked to. While documents are
    /// open, receivables and payables must therefore stay where they are.
    async fn check_change(
        db: &DatabaseConnection,
        role: AccountRole,
        account_id: Option<&str>,
    ) -> Result<(), AppError> {
        let db_err = |e: DbErr| AppError::Database(e.to_string());
        if let Some(id) = account_id {
            let acct = AccountRepo::find_by_id(db, id).await.map_err(db_err)?;
            let acct = acct.ok_or_else(|| AppError::NotFound("Account not found".to_string()))?;
            if !role.accepts(&acct.account_type) {
                return Err(AppError::Validation(format!(
                    "Account {} has the wrong type ({}) for '{}'",
                    acct.number,
                    acct.account_type,
                    role.key()
                )));
            }
        }
        let open = match role {
            AccountRole::Receivables => {
                let open = [InvoiceStatus::Sent, InvoiceStatus::Overdue, InvoiceStatus::Partial];
                let open = invoice::Column::Status.is_in(open.map(|s| s.as_str()));
                invoice::Entity::find().filter(open).count(db).await.map_err(db_err)?
            }
            AccountRole::Payables => {
                let open = expense::Column::Status.eq(ExpenseStatus::Approved.as_str());
                expense::Entity::find().filter(open).count(db).await.map_err(db_err)?
            }
            _ => 0,
        };
        if open > 0 {
            return Err(AppError::Validation(format!(
                "'{}' cannot be changed while {open} documents are unpaid",
                role.key()
            )));
        }
        Ok(())
    }

    pub async fn bulk_update(
        db: &DatabaseConnection,
        updates: Vec<(String, Option<String>)>,
    ) -> Result<Vec<default_account::Model>, AppError> {
        // Either all of them are changed or none.
        for (key, account_id) in &updates {
            Self::checked(db, key, account_id.as_deref()).await?;
        }
        let mut results = Vec::new();
        for (key, account_id) in updates {
            let updated = Self::update(db, &key, account_id).await?;
            results.push(updated);
        }
        Ok(results)
    }
}
