use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// One thing a bank transaction was matched with. A match that was undone stays.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "bank_matches")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub bank_transaction_id: String,
    /// invoice, expense, payout, account, entry or difference
    pub kind: String,
    pub target_id: Option<String>,
    /// The part of the transaction, with its sign.
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub amount: rust_decimal::Decimal,
    /// The entry this match made, or for `entry` the one that was there before.
    pub journal_entry_id: Option<String>,
    pub payment_id: Option<String>,
    /// Status of a payout, or of its payroll run, before the match.
    pub status_before: Option<String>,
    pub created_at: chrono::NaiveDateTime,
    pub undone_at: Option<chrono::NaiveDateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
