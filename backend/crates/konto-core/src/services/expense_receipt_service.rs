//! The files of an expense. Earlier versions kept a single one apart, named in
//! `expense.receipt_url`; it is shown together with the others.
use std::path::Path;

use chrono::Utc;
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_db::entities::{expense, expense_receipt};
use konto_db::repository::expense_receipt_repo::ExpenseReceiptRepo;
use konto_db::repository::expense_repo::ExpenseRepo;
use sea_orm::{DatabaseConnection, DbErr, Set};
use uuid::Uuid;

use super::books_service;
use super::public_files;
use super::storage::StorageService;

pub struct ExpenseReceiptService;

/// Before the id of the expense: the receipt that was kept apart.
const FIRST: &str = "first-";

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn missing() -> AppError {
    AppError::NotFound("Receipt not found".to_string())
}

fn first(exp: &expense::Model) -> Option<expense_receipt::Model> {
    let name = Path::new(exp.receipt_url.as_deref()?).file_name()?.to_str()?.to_string();
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let mime_type = match ending.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        _ => "application/octet-stream",
    };
    Some(expense_receipt::Model {
        id: format!("{FIRST}{}", exp.id),
        expense_id: exp.id.clone(),
        line_id: None,
        file_name: format!("receipt.{ending}"),
        storage_key: format!("receipts/{name}"),
        file_size: 0,
        mime_type: mime_type.into(),
        uploaded_at: exp.created_at.and_utc(),
    })
}

impl ExpenseReceiptService {
    /// The oldest first.
    pub async fn list_by_expense(
        db: &DatabaseConnection,
        expense_id: &str,
    ) -> Result<Vec<expense_receipt::Model>, AppError> {
        let expense = ExpenseRepo::find_by_id(db, expense_id).await.map_err(db_err)?
            .ok_or_else(|| AppError::NotFound("Expense not found".into()))?;
        let others = ExpenseReceiptRepo::find_by_expense(db, expense_id).await.map_err(db_err)?;
        Ok(first(&expense).into_iter().chain(others).collect())
    }

    pub async fn find(db: &DatabaseConnection, id: &str) -> Result<expense_receipt::Model, AppError> {
        let found = match id.strip_prefix(FIRST) {
            Some(expense) => ExpenseRepo::find_by_id(db, expense).await.map_err(db_err)?.as_ref().and_then(first),
            None => ExpenseReceiptRepo::find_by_id(db, id).await.map_err(db_err)?,
        };
        found.ok_or_else(missing)
    }

    pub async fn upload(
        db: &DatabaseConnection,
        storage: &dyn StorageService,
        expense_id: &str,
        file_name: &str,
        data: &[u8],
        mime_type: &str,
    ) -> Result<expense_receipt::Model, AppError> {
        if ExpenseRepo::find_by_id(db, expense_id).await.map_err(db_err)?.is_none() {
            return Err(AppError::NotFound("Expense not found".into()));
        }
        let id = Uuid::new_v4().to_string();
        // Only letters and digits, so that a name cannot lead out of the folder.
        let ext: String = file_name.rsplit('.').next().unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).take(8).collect();
        let storage_key = format!("expense-receipts/{expense_id}/{id}.{ext}");
        storage.upload(&storage_key, data, mime_type).await?;

        let model = expense_receipt::ActiveModel {
            id: Set(id),
            expense_id: Set(expense_id.to_string()),
            line_id: Set(None),
            file_name: Set(file_name.to_string()),
            storage_key: Set(storage_key),
            file_size: Set(data.len() as i64),
            mime_type: Set(mime_type.to_string()),
            uploaded_at: Set(Utc::now()),
        };
        ExpenseReceiptRepo::create(db, model).await.map_err(db_err)
    }

    pub async fn download(
        db: &DatabaseConnection,
        storage: &dyn StorageService,
        id: &str,
    ) -> Result<(expense_receipt::Model, Vec<u8>), AppError> {
        let receipt = Self::find(db, id).await?;
        let data = match storage.download(&receipt.storage_key).await {
            // From before receipts were kept in the (encrypted) storage.
            Err(_) if id.starts_with(FIRST) => {
                public_files::read(&Path::new(public_files::DIR).join(&receipt.storage_key)).map_err(|_| missing())?
            }
            other => other?,
        };
        Ok((receipt, data))
    }

    pub async fn delete(
        db: &DatabaseConnection,
        storage: &dyn StorageService,
        id: &str,
    ) -> Result<(), AppError> {
        let receipt = Self::find(db, id).await?;
        let status = ExpenseRepo::find_by_id(db, &receipt.expense_id).await.map_err(db_err)?.map(|e| e.status);
        let booked = status.is_some_and(|s| s != ExpenseStatus::Pending.as_str());
        books_service::ensure_removable(db, booked).await?;
        let Some(expense) = id.strip_prefix(FIRST) else {
            storage.delete(&receipt.storage_key).await?;
            ExpenseReceiptRepo::delete(db, id).await.map_err(db_err)?;
            return Ok(());
        };
        let model: expense::ActiveModel = expense::ActiveModel {
            id: Set(expense.to_string()),
            receipt_url: Set(None),
            updated_at: Set(Utc::now().naive_utc()),
            ..Default::default()
        };
        ExpenseRepo::update(db, model).await.map_err(db_err)?;
        // Very old ones are not in the storage; nothing points to them any more.
        let _ = storage.delete(&receipt.storage_key).await;
        Ok(())
    }
}
