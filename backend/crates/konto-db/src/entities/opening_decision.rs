use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "opening_decisions")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub journal_entry_id: String,
    pub counted: bool,
    pub decided_by: Option<String>,
    pub decided_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
