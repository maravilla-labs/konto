use sea_orm::*;
use konto_common::enums::EmployeeStatus;

use crate::entities::employee::{self, Entity as EmployeeEntity};

pub struct EmployeeRepo;

impl EmployeeRepo {
    pub async fn find_all(db: &impl ConnectionTrait) -> Result<Vec<employee::Model>, DbErr> {
        EmployeeEntity::find()
            .order_by_asc(employee::Column::LastName)
            .all(db)
            .await
    }

    pub async fn find_active(db: &impl ConnectionTrait) -> Result<Vec<employee::Model>, DbErr> {
        EmployeeEntity::find()
            .filter(employee::Column::Status.eq(EmployeeStatus::Active.as_str()))
            .order_by_asc(employee::Column::LastName)
            .all(db)
            .await
    }

    /// Everyone employed at some point between `first` and `last`. Someone who
    /// left since then still belongs to the runs of the months before.
    pub async fn find_employed(
        db: &impl ConnectionTrait,
        first: chrono::NaiveDate,
        last: chrono::NaiveDate,
    ) -> Result<Vec<employee::Model>, DbErr> {
        use employee::Column;
        EmployeeEntity::find()
            .filter(Column::EmploymentStart.lte(last))
            .filter(
                Condition::any()
                    .add(Column::EmploymentEnd.gte(first))
                    .add(
                        Column::EmploymentEnd
                            .is_null()
                            .and(Column::Status.eq(EmployeeStatus::Active.as_str())),
                    ),
            )
            .filter(Column::Status.ne(EmployeeStatus::Inactive.as_str()))
            .order_by_asc(Column::LastName)
            .all(db)
            .await
    }

    pub async fn find_by_id(
        db: &impl ConnectionTrait,
        id: &str,
    ) -> Result<Option<employee::Model>, DbErr> {
        EmployeeEntity::find_by_id(id).one(db).await
    }

    pub async fn create(
        db: &impl ConnectionTrait,
        model: employee::ActiveModel,
    ) -> Result<employee::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn update(
        db: &impl ConnectionTrait,
        model: employee::ActiveModel,
    ) -> Result<employee::Model, DbErr> {
        model.update(db).await
    }

    pub async fn delete(db: &impl ConnectionTrait, id: &str) -> Result<DeleteResult, DbErr> {
        EmployeeEntity::delete_by_id(id).exec(db).await
    }
}
