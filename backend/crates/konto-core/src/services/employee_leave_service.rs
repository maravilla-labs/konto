//! Entering unpaid leave.

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::employee_leave;
use konto_db::repository::employee_leave_repo::EmployeeLeaveRepo;
use konto_db::repository::employee_repo::EmployeeRepo;
use sea_orm::{DatabaseConnection, DbErr, Set};
use uuid::Uuid;

pub struct EmployeeLeaveService;

fn database(error: DbErr) -> AppError {
    AppError::Database(error.to_string())
}

impl EmployeeLeaveService {
    pub async fn list(
        db: &DatabaseConnection,
        employee_id: &str,
    ) -> Result<Vec<employee_leave::Model>, AppError> {
        EmployeeLeaveRepo::find_by_employee(db, employee_id).await.map_err(database)
    }

    /// Approved payroll runs stay as they are.
    pub async fn create(
        db: &DatabaseConnection,
        employee_id: &str,
        start_date: NaiveDate,
        end_date: NaiveDate,
        bvg_continues: bool,
    ) -> Result<employee_leave::Model, AppError> {
        if end_date < start_date {
            return Err(AppError::Validation("The leave ends before it starts".into()));
        }
        if EmployeeRepo::find_by_id(db, employee_id).await.map_err(database)?.is_none() {
            return Err(AppError::NotFound("Employee not found".into()));
        }
        let others = Self::list(db, employee_id).await?;
        if others.iter().any(|l| l.start_date <= end_date && start_date <= l.end_date) {
            return Err(AppError::Conflict("There is already unpaid leave on some of these days".into()));
        }
        let model = employee_leave::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            employee_id: Set(employee_id.to_string()),
            start_date: Set(start_date),
            end_date: Set(end_date),
            bvg_continues: Set(bvg_continues),
            created_at: Set(Utc::now().naive_utc()),
        };
        EmployeeLeaveRepo::create(db, model).await.map_err(database)
    }

    pub async fn delete(db: &DatabaseConnection, employee_id: &str, id: &str) -> Result<(), AppError> {
        if !Self::list(db, employee_id).await?.iter().any(|l| l.id == id) {
            return Err(AppError::NotFound("Leave not found".into()));
        }
        EmployeeLeaveRepo::delete(db, id).await.map_err(database)?;
        Ok(())
    }
}
