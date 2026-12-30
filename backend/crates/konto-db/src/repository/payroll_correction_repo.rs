use sea_orm::*;

use crate::entities::payroll_correction::{self, Column, Entity};

pub struct PayrollCorrectionRepo;

impl PayrollCorrectionRepo {
    /// Oldest first.
    pub async fn find_all(db: &DatabaseConnection) -> Result<Vec<payroll_correction::Model>, DbErr> {
        Entity::find().order_by_asc(Column::CreatedAt).all(db).await
    }

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: &str,
    ) -> Result<Option<payroll_correction::Model>, DbErr> {
        Entity::find_by_id(id).one(db).await
    }

    pub async fn create(
        db: &DatabaseConnection,
        model: payroll_correction::ActiveModel,
    ) -> Result<payroll_correction::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn settle(db: &DatabaseConnection, id: &str, run_id: &str) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::SettledRunId, sea_query::Expr::value(run_id))
            .filter(Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    pub async fn delete(db: &DatabaseConnection, id: &str) -> Result<DeleteResult, DbErr> {
        Entity::delete_by_id(id).exec(db).await
    }
}
