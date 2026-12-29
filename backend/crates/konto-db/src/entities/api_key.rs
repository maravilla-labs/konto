use sea_orm::entity::prelude::*;

/// Not `Serialize`, so the hash cannot end up in an answer or the audit log.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "api_keys")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// The key acts as this user.
    pub user_id: String,
    pub name: String,
    /// The first characters, to recognise it in a list.
    pub start: String,
    #[sea_orm(unique)]
    pub key_hash: String,
    pub read_only: bool,
    /// The last day it works.
    pub expires_on: Option<chrono::NaiveDate>,
    pub last_used_on: Option<chrono::NaiveDate>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::UserId",
        to = "super::user::Column::Id"
    )]
    User,
}

impl Related<super::user::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::User.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
