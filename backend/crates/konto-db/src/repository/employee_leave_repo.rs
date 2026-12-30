use sea_orm::*;

use crate::entities::employee_leave::{self, Entity};

pub struct EmployeeLeaveRepo;

impl EmployeeLeaveRepo {
    pub async fn find_all(db: &DatabaseConnection) -> Result<Vec<employee_leave::Model>, DbErr> {
        Entity::find().order_by_asc(employee_leave::Column::StartDate).all(db).await
    }

    pub async fn find_by_employee(
        db: &DatabaseConnection,
        employee_id: &str,
    ) -> Result<Vec<employee_leave::Model>, DbErr> {
        Entity::find()
            .filter(employee_leave::Column::EmployeeId.eq(employee_id))
            .order_by_asc(employee_leave::Column::StartDate)
            .all(db)
            .await
    }

    pub async fn create(
        db: &DatabaseConnection,
        model: employee_leave::ActiveModel,
    ) -> Result<employee_leave::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn delete(db: &DatabaseConnection, id: &str) -> Result<DeleteResult, DbErr> {
        Entity::delete_by_id(id).exec(db).await
    }
}
