use sea_orm::*;

use crate::entities::payroll_setting::{self, Entity as PayrollSettingEntity};

pub struct PayrollSettingRepo;

impl PayrollSettingRepo {
    /// All sets, oldest year first.
    pub async fn find_all(db: &impl ConnectionTrait) -> Result<Vec<payroll_setting::Model>, DbErr> {
        PayrollSettingEntity::find()
            .order_by_asc(payroll_setting::Column::Year)
            .all(db)
            .await
    }

    pub async fn find_by_year(
        db: &impl ConnectionTrait,
        year: i32,
    ) -> Result<Option<payroll_setting::Model>, DbErr> {
        PayrollSettingEntity::find()
            .filter(payroll_setting::Column::Year.eq(year))
            .one(db)
            .await
    }

    /// The paying account belongs to the company, not to a year.
    pub async fn set_payment_account(
        db: &impl ConnectionTrait,
        bank_account_id: Option<String>,
        clearing_number: Option<String>,
    ) -> Result<UpdateResult, DbErr> {
        PayrollSettingEntity::update_many()
            .col_expr(payroll_setting::Column::PaymentBankAccountId, bank_account_id.into())
            .col_expr(payroll_setting::Column::CompanyClearingNumber, clearing_number.into())
            .exec(db)
            .await
    }

    /// Like the paying account, this belongs to the company.
    pub async fn set_thirteenth_accrual(db: &impl ConnectionTrait, on: bool) -> Result<UpdateResult, DbErr> {
        PayrollSettingEntity::update_many()
            .col_expr(payroll_setting::Column::ThirteenthAccrual, on.into())
            .exec(db)
            .await
    }

    pub async fn create(
        db: &impl ConnectionTrait,
        model: payroll_setting::ActiveModel,
    ) -> Result<payroll_setting::Model, DbErr> {
        model.insert(db).await
    }

    pub async fn update(
        db: &impl ConnectionTrait,
        model: payroll_setting::ActiveModel,
    ) -> Result<payroll_setting::Model, DbErr> {
        model.update(db).await
    }
}
