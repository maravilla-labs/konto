use chrono::NaiveDate;
use sea_orm::*;

use crate::entities::{api_key, user};

pub struct ApiKeyRepo;

impl ApiKeyRepo {
    pub async fn create(db: &DatabaseConnection, model: api_key::ActiveModel) -> Result<api_key::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn find_by_id(db: &DatabaseConnection, id: &str) -> Result<Option<api_key::Model>, DbErr> {
        api_key::Entity::find_by_id(id).one(db).await
    }

    pub async fn find_by_hash(db: &DatabaseConnection, hash: &str) -> Result<Option<api_key::Model>, DbErr> {
        api_key::Entity::find().filter(api_key::Column::KeyHash.eq(hash)).one(db).await
    }

    /// With their owners, newest first; those of one user or of everybody.
    pub async fn find_with_owner(
        db: &DatabaseConnection,
        user_id: Option<&str>,
    ) -> Result<Vec<(api_key::Model, Option<user::Model>)>, DbErr> {
        let mut query = api_key::Entity::find().find_also_related(user::Entity);
        if let Some(user_id) = user_id {
            query = query.filter(api_key::Column::UserId.eq(user_id));
        }
        query.order_by_desc(api_key::Column::CreatedAt).all(db).await
    }

    pub async fn set_last_used(db: &DatabaseConnection, id: &str, day: NaiveDate) -> Result<(), DbErr> {
        api_key::Entity::update_many()
            .col_expr(api_key::Column::LastUsedOn, day.into())
            .filter(api_key::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    /// Whether the entry still had the old hash.
    pub async fn replace_hash(db: &DatabaseConnection, old: &str, new: &str, start: &str) -> Result<bool, DbErr> {
        let done = api_key::Entity::update_many()
            .col_expr(api_key::Column::KeyHash, new.into())
            .col_expr(api_key::Column::Start, start.into())
            .filter(api_key::Column::KeyHash.eq(old))
            .exec(db)
            .await?;
        Ok(done.rows_affected == 1)
    }

    pub async fn delete(db: &DatabaseConnection, id: &str) -> Result<(), DbErr> {
        api_key::Entity::delete_by_id(id).exec(db).await?;
        Ok(())
    }
}
