use sea_orm::*;

use crate::entities::payroll_run::{self, Entity as PayrollRunEntity};

pub struct PayrollRunRepo;

impl PayrollRunRepo {
    /// Take the run for a change, if it is in one of these states. This is the
    /// first write of the transaction, so others wait until it ends.
    pub async fn claim(
        db: &impl ConnectionTrait,
        id: &str,
        statuses: &[&str],
    ) -> Result<bool, DbErr> {
        let now = chrono::Utc::now().naive_utc();
        let result = PayrollRunEntity::update_many()
            .col_expr(payroll_run::Column::UpdatedAt, sea_orm::sea_query::Expr::value(now))
            .filter(payroll_run::Column::Id.eq(id))
            .filter(payroll_run::Column::Status.is_in(statuses.iter().copied()))
            .exec(db)
            .await?;
        Ok(result.rows_affected == 1)
    }

    pub async fn find_all(db: &impl ConnectionTrait) -> Result<Vec<payroll_run::Model>, DbErr> {
        PayrollRunEntity::find()
            .order_by_desc(payroll_run::Column::PeriodYear)
            .order_by_desc(payroll_run::Column::PeriodMonth)
            .all(db)
            .await
    }

    pub async fn find_by_id(
        db: &impl ConnectionTrait,
        id: &str,
    ) -> Result<Option<payroll_run::Model>, DbErr> {
        PayrollRunEntity::find_by_id(id).one(db).await
    }

    pub async fn find_by_period(
        db: &impl ConnectionTrait,
        month: i32,
        year: i32,
    ) -> Result<Option<payroll_run::Model>, DbErr> {
        PayrollRunEntity::find()
            .filter(payroll_run::Column::PeriodMonth.eq(month))
            .filter(payroll_run::Column::PeriodYear.eq(year))
            .one(db)
            .await
    }

    pub async fn create(
        db: &impl ConnectionTrait,
        model: payroll_run::ActiveModel,
    ) -> Result<payroll_run::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn update(
        db: &impl ConnectionTrait,
        model: payroll_run::ActiveModel,
    ) -> Result<payroll_run::Model, DbErr> {
        model.update(db).await
    }

    pub async fn delete(db: &impl ConnectionTrait, id: &str) -> Result<DeleteResult, DbErr> {
        PayrollRunEntity::delete_by_id(id).exec(db).await
    }
}
