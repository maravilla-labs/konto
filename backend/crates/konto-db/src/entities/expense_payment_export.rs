use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// One expense written into one payment file. It says nothing about whether the
/// bank carried the payment out.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "expense_payment_exports")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// `MsgId` of the pain.001 file.
    pub message_id: String,
    pub expense_id: String,
    pub bank_account_id: String,
    pub iban: String,
    pub currency: String,
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub amount: rust_decimal::Decimal,
    pub execution_date: chrono::NaiveDate,
    pub created_by: Option<String>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
