use sea_orm::*;

use crate::entities::employee_leave::{self, Entity};

pub struct EmployeeLeaveRepo;

impl EmployeeLeaveRepo {
    pub async fn find_all(db: &impl ConnectionTrait) -> Result<Vec<employee_leave::Model>, DbErr> {
        Entity::find().order_by_asc(employee_leave::Column::StartDate).all(db).await
    }

    pub async fn find_by_employee(
        db: &impl ConnectionTrait,
        employee_id: &str,
    ) -> Result<Vec<employee_leave::Model>, DbErr> {
        Entity::find()
            .filter(employee_leave::Column::EmployeeId.eq(employee_id))
            .order_by_asc(employee_leave::Column::StartDate)
            .all(db)
            .await
    }

    pub async fn create(
        db: &impl ConnectionTrait,
        model: employee_leave::ActiveModel,
    ) -> Result<employee_leave::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn delete(db: &impl ConnectionTrait, id: &str) -> Result<DeleteResult, DbErr> {
        Entity::delete_by_id(id).exec(db).await
    }
}
