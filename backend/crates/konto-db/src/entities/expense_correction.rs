use sea_orm::entity::prelude::*;

/// Something that happened to an approved expense. `corrected` and `checked` are
/// history; `settled` pays what a correction left open.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "expense_corrections")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub expense_id: String,
    pub kind: String,
    pub user_id: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub old_values: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub new_values: Option<String>,
    /// Change of what is still to be paid; below zero the supplier owes us.
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub open_amount: rust_decimal::Decimal,
    /// The same in the ledger currency, as it stands on the payables account.
    #[sea_orm(column_type = "Decimal(Some((15, 2)))")]
    pub open_base: rust_decimal::Decimal,
    /// The entry that moved money or the payables account for this row.
    pub journal_entry_id: Option<String>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
