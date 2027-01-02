use sea_orm::*;

use crate::entities::payroll_correction::{self, Column, Entity};

pub struct PayrollCorrectionRepo;

impl PayrollCorrectionRepo {
    /// Oldest first.
    pub async fn find_all(db: &impl ConnectionTrait) -> Result<Vec<payroll_correction::Model>, DbErr> {
        Entity::find().order_by_asc(Column::CreatedAt).all(db).await
    }

    pub async fn find_by_id(
        db: &impl ConnectionTrait,
        id: &str,
    ) -> Result<Option<payroll_correction::Model>, DbErr> {
        Entity::find_by_id(id).one(db).await
    }

    pub async fn create(
        db: &impl ConnectionTrait,
        model: payroll_correction::ActiveModel,
    ) -> Result<payroll_correction::Model, DbErr> {
        model.insert(db).await
    }

    /// True when the open correction is now settled by this run.
    pub async fn settle(
        db: &impl ConnectionTrait,
        id: &str,
        run_id: &str,
        entry_id: Option<&str>,
    ) -> Result<bool, DbErr> {
        let result = Entity::update_many()
            .col_expr(Column::SettledRunId, sea_query::Expr::value(run_id))
            .col_expr(Column::JournalEntryId, sea_query::Expr::value(entry_id.map(str::to_string)))
            .filter(Column::Id.eq(id))
            .filter(Column::SettledRunId.is_null())
            .exec(db)
            .await?;
        Ok(result.rows_affected == 1)
    }

    /// The journal entries of the corrections a run settled.
    pub async fn entries_of_run(db: &impl ConnectionTrait, run_id: &str) -> Result<Vec<String>, DbErr> {
        let settled = Entity::find().filter(Column::SettledRunId.eq(run_id)).all(db).await?;
        Ok(settled.into_iter().filter_map(|c| c.journal_entry_id).collect())
    }

    /// True when it was still open and is gone.
    pub async fn delete_open(db: &impl ConnectionTrait, id: &str) -> Result<bool, DbErr> {
        let result = Entity::delete_many()
            .filter(Column::Id.eq(id))
            .filter(Column::SettledRunId.is_null())
            .exec(db)
            .await?;
        Ok(result.rows_affected == 1)
    }

    /// A write that changes nothing: it makes the transaction the only writer.
    pub async fn lock(db: &impl ConnectionTrait) -> Result<(), DbErr> {
        Entity::delete_many().filter(Column::Id.is_null()).exec(db).await?;
        Ok(())
    }
}
