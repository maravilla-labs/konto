use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// What an imported statement says about its period, in the account's currency.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "bank_statements")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub bank_account_id: String,
    pub import_batch_id: String,
    pub from_date: Option<chrono::NaiveDate>,
    pub to_date: Option<chrono::NaiveDate>,
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub opening_balance: Option<rust_decimal::Decimal>,
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub closing_balance: Option<rust_decimal::Decimal>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
