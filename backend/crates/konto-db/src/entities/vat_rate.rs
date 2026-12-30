use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "vat_rates")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    #[sea_orm(unique)]
    pub code: String,
    pub name: String,
    #[sea_orm(column_type = "Decimal(Some((5, 2)))")]
    pub rate: rust_decimal::Decimal,
    pub vat_type: String,
    pub vat_category: String,
    pub is_active: bool,
    pub valid_from: Option<chrono::NaiveDate>,
    pub valid_to: Option<chrono::NaiveDate>,
    /// Accounts of this rate. Without them the accounts of the roles are used.
    pub revenue_account_id: Option<String>,
    /// VAT owed, on sales and on purchases where the buyer owes the tax
    pub tax_account_id: Option<String>,
    pub input_account_id: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
