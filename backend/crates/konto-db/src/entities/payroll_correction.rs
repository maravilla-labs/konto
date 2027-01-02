use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// An approved month calculated again: what differs, for one employee.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "payroll_corrections")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub employee_id: String,
    /// The corrected month.
    pub year: i32,
    pub month: i32,
    pub reason: Option<String>,
    /// What the month amounted to before this correction, as JSON.
    pub old_amounts: String,
    /// What this correction adds to it, as JSON.
    pub difference: String,
    /// Part of the gross difference that is 13th salary.
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub thirteenth: rust_decimal::Decimal,
    /// How the month is calculated now.
    pub details: String,
    /// The rates and data of the person it was calculated with.
    pub basis: String,
    /// The run whose salary settles it. Empty while open.
    pub settled_run_id: Option<String>,
    /// The journal entry it was booked with when the run was approved.
    pub journal_entry_id: Option<String>,
    pub created_by: String,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
