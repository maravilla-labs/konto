use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// One booking of the 13th salary as expense and liability, or its release.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "thirteenth_accruals")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub employee_id: String,
    /// The year the 13th salary belongs to.
    pub year: i32,
    /// Positive builds the liability up, negative releases it.
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub gross: rust_decimal::Decimal,
    /// The employer's contributions on it.
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub contributions: rust_decimal::Decimal,
    /// Empty for a catch-up entry.
    pub payroll_run_id: Option<String>,
    pub journal_entry_id: String,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
