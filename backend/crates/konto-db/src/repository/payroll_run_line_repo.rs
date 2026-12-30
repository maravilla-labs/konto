use sea_orm::*;

use crate::entities::employee;
use crate::entities::payroll_run_line::{self, Entity as PayrollRunLineEntity};

pub struct PayrollRunLineRepo;

impl PayrollRunLineRepo {
    pub async fn find_by_run(
        db: &impl ConnectionTrait,
        run_id: &str,
    ) -> Result<Vec<payroll_run_line::Model>, DbErr> {
        PayrollRunLineEntity::find()
            .filter(payroll_run_line::Column::PayrollRunId.eq(run_id))
            .all(db)
            .await
    }

    /// Lines of the employee records linked to a user.
    pub async fn find_by_user(
        db: &impl ConnectionTrait,
        user_id: &str,
    ) -> Result<Vec<payroll_run_line::Model>, DbErr> {
        PayrollRunLineEntity::find()
            .inner_join(employee::Entity)
            .filter(employee::Column::UserId.eq(user_id))
            .all(db)
            .await
    }

    pub async fn create(
        db: &impl ConnectionTrait,
        model: payroll_run_line::ActiveModel,
    ) -> Result<payroll_run_line::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn delete_by_run(
        db: &impl ConnectionTrait,
        run_id: &str,
    ) -> Result<DeleteResult, DbErr> {
        PayrollRunLineEntity::delete_many()
            .filter(payroll_run_line::Column::PayrollRunId.eq(run_id))
            .exec(db)
            .await
    }
}
