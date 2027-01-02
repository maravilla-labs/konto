use sea_orm::entity::prelude::*;

/// An entry that corrects a return already handed in: its VAT belongs to that
/// period, not to the one its date falls in.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "vat_prior_corrections")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub journal_entry_id: String,
    pub period_from: chrono::NaiveDate,
    pub period_to: chrono::NaiveDate,
    /// The day Konto booked it: the report of that time lists it.
    pub noted_on: chrono::NaiveDate,
    /// The entry this one takes back, which therefore cannot be reversed again.
    pub reverses: Option<String>,
    /// Set if the entry counts in the figures of this day, not under corrections.
    pub counted_on: Option<Date>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
