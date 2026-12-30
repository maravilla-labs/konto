use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "journal_entries")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub date: chrono::NaiveDate,
    pub reference: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub description: String,
    pub status: String,
    pub currency_id: Option<String>,
    #[sea_orm(column_type = "Decimal(Some((12, 6)))", nullable)]
    pub exchange_rate: Option<rust_decimal::Decimal>,
    pub created_by: Option<String>,
    /// Id of the bexio journal row this entry was imported from.
    pub bexio_id: Option<i32>,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Running number, time and person of posting; set when the entry is posted
    pub posting_number: Option<i64>,
    pub posted_at: Option<chrono::NaiveDateTime>,
    pub posted_by: Option<String>,
    /// The entry this one reverses
    pub reverses_id: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(has_many = "super::journal_line::Entity")]
    Lines,
}

impl Related<super::journal_line::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Lines.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
