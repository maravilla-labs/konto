use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr, EntityTrait};

use crate::entities::payroll_debt_repayment::{ActiveModel, Entity, Model};

pub struct PayrollDebtRepaymentRepo;

impl PayrollDebtRepaymentRepo {
    pub async fn find_all(db: &impl ConnectionTrait) -> Result<Vec<Model>, DbErr> {
        Entity::find().all(db).await
    }

    pub async fn create(db: &impl ConnectionTrait, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(db).await
    }
}
