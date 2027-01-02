use chrono::Utc;
use konto_common::error::AppError;
use konto_common::enums::ImportStatus;
use konto_db::entities::import_job;
use konto_db::repository::import_repo::ImportRepo;
use sea_orm::{DatabaseConnection, Set};
use uuid::Uuid;

use crate::services::chart_service::ChartKind;

use super::accounts_csv::parse_accounts_csv;
use super::accounts_import::execute_accounts_import;
use super::contacts_csv::parse_contacts_csv;
use super::contacts_import::execute_contacts_import;
use super::journal_import::execute_journal_import;
use super::journal_xlsx::parse_journal_xlsx;
use super::open_items_import::{execute_open_items_import, parse_open_items};
use super::opening_import::{execute_opening_import, parse_opening};
use super::projects_import::execute_projects_import;
use super::projects_xlsx::parse_projects_xlsx;
use super::time_entries_csv::parse_time_entries_csv;
use super::time_entries_import::execute_time_entries_import;

pub struct ImportService;

impl ImportService {
    pub async fn upload(
        db: &DatabaseConnection,
        import_type: &str,
        file_name: &str,
        file_data: Vec<u8>,
        created_by: Option<String>,
    ) -> Result<import_job::Model, AppError> {
        refuse_journal_in_german_books(db, import_type).await?;
        let now = Utc::now().naive_utc();

        let model = import_job::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            import_type: Set(import_type.to_string()),
            file_name: Set(file_name.to_string()),
            file_data: Set(file_data),
            status: Set("uploaded".to_string()),
            total_rows: Set(None),
            imported_rows: Set(None),
            error_rows: Set(None),
            preview_data: Set(None),
            error_log: Set(None),
            created_by: Set(created_by),
            created_at: Set(now),
            updated_at: Set(now),
        };

        ImportRepo::create(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn preview(
        db: &DatabaseConnection,
        import_id: &str,
    ) -> Result<serde_json::Value, AppError> {
        let job = ImportRepo::find_by_id(db, import_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Import job not found".to_string()))?;
        refuse_journal_in_german_books(db, &job.import_type).await?;

        let data = &job.file_data;
        let preview = match job.import_type.as_str() {
            "accounts" => preview_rows(parse_accounts_csv(data, ChartKind::of(db).await?)?),
            "contacts" => preview_rows(parse_contacts_csv(data)?),
            "time_entries" => preview_rows(parse_time_entries_csv(data)?),
            "projects" => preview_rows(parse_projects_xlsx(data)?),
            "journal" => preview_rows(parse_journal_xlsx(data)?),
            "opening_balances" => preview_rows(parse_opening(data)?),
            "open_items" => preview_rows(parse_open_items(data)?),
            _ => return Err(AppError::BadRequest("Unknown import type".to_string())),
        };

        // Update job with preview
        let mut active: import_job::ActiveModel = job.into();
        active.status = Set("previewed".to_string());
        active.preview_data = Set(Some(preview.to_string()));
        active.total_rows = Set(preview.get("total").and_then(|v| v.as_i64()).map(|v| v as i32));
        active.updated_at = Set(Utc::now().naive_utc());
        ImportRepo::update(db, active)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(preview)
    }

    pub async fn execute(
        db: &DatabaseConnection,
        import_id: &str,
    ) -> Result<import_job::Model, AppError> {
        let job = ImportRepo::find_by_id(db, import_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Import job not found".to_string()))?;
        refuse_journal_in_german_books(db, &job.import_type).await?;

        if job.status != ImportStatus::Previewed.as_str() && job.status != ImportStatus::Uploaded.as_str() {
            return Err(AppError::BadRequest("Import already executed or failed".to_string()));
        }

        let data = &job.file_data;
        let outcome = match job.import_type.as_str() {
            "accounts" => execute_accounts_import(db, data).await?,
            "contacts" => execute_contacts_import(db, data).await?,
            "time_entries" => execute_time_entries_import(db, data).await?,
            "projects" => execute_projects_import(db, data).await?,
            "journal" => execute_journal_import(db, data).await?,
            "opening_balances" => execute_opening_import(db, data).await?,
            "open_items" => execute_open_items_import(db, data).await?,
            _ => return Err(AppError::BadRequest("Unknown import type".to_string())),
        };
        let (total, imported, errors) = (outcome.total, outcome.imported, outcome.errors);
        let log = outcome.into_log();
        let error_log =
            (!log.is_empty()).then(|| serde_json::to_string(&log).unwrap_or_default());

        let mut active: import_job::ActiveModel = job.into();
        active.status = Set("executed".to_string());
        active.total_rows = Set(Some(total));
        active.imported_rows = Set(Some(imported));
        active.error_rows = Set(Some(errors));
        active.error_log = Set(error_log);
        active.updated_at = Set(Utc::now().naive_utc());

        ImportRepo::update(db, active)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }
}

/// The journal of bexio is numbered like the Swiss chart.
async fn refuse_journal_in_german_books(db: &DatabaseConnection, import_type: &str) -> Result<(), AppError> {
    if import_type == "journal" && ChartKind::of(db).await?.is_german() {
        return Err(AppError::Refused {
            code: "swiss_only",
            message: "The bexio journal is for Swiss books and cannot be imported into German books.".into(),
        });
    }
    Ok(())
}

fn preview_rows<T: serde::Serialize>(rows: Vec<T>) -> serde_json::Value {
    let total = rows.len();
    let preview: Vec<_> = rows.into_iter().take(20).collect();
    serde_json::json!({ "total": total, "preview": preview })
}
