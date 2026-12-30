use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::payroll_setting;
use konto_db::repository::payroll_setting_repo::PayrollSettingRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;
use sea_orm::{ActiveModelTrait, DatabaseConnection, IntoActiveModel, Set};

use super::payroll_accrual;
use super::payroll_bvg::PART_MONTHS;
use super::payroll_days::PART_MONTH_METHODS;
use super::payroll_thirteenth::PAYMENTS;

pub struct PayrollSettingsService;

/// Rules for special cases. A missing value stays as it is.
#[derive(Debug, Default)]
pub struct PayrollRules {
    pub ahv_allowance_year: Option<Decimal>,
    pub part_month_method: Option<String>,
    pub bvg_part_month: Option<String>,
    pub thirteenth_payment: Option<String>,
    pub thirteenth_month: Option<i32>,
    pub thirteenth_first_month: Option<i32>,
    /// Book the 13th salary month by month. Belongs to all years.
    pub thirteenth_accrual: Option<bool>,
}

impl PayrollRules {
    fn apply(self, set: &mut payroll_setting::Model) -> Result<(), AppError> {
        let known = |value: Option<String>, all: &[&str]| match value {
            Some(v) if !all.contains(&v.as_str()) => {
                Err(AppError::Validation(format!("Unknown value '{v}'. Possible are: {}", all.join(", "))))
            }
            value => Ok(value),
        };
        if let Some(amount) = self.ahv_allowance_year {
            if amount < Decimal::ZERO {
                return Err(AppError::Validation("The allowance cannot be negative".into()));
            }
            set.ahv_allowance_year = amount;
        }
        if let Some(method) = known(self.part_month_method, &PART_MONTH_METHODS)? {
            set.part_month_method = method;
        }
        if let Some(method) = known(self.bvg_part_month, &PART_MONTHS)? {
            set.bvg_part_month = method;
        }
        if let Some(payment) = known(self.thirteenth_payment, &PAYMENTS)? {
            set.thirteenth_payment = Some(payment);
        }
        set.thirteenth_month = self.thirteenth_month.unwrap_or(set.thirteenth_month);
        set.thirteenth_first_month = self.thirteenth_first_month.unwrap_or(set.thirteenth_first_month);
        let (first, second) = (set.thirteenth_first_month, set.thirteenth_month);
        if !(1..=12).contains(&first) || !(1..=12).contains(&second) {
            return Err(AppError::Validation("Month must be 1-12".into()));
        }
        if set.thirteenth_payment.as_deref() == Some("halves") && first >= second {
            return Err(AppError::Validation(
                "The first half of the 13th salary must be paid before the second".into(),
            ));
        }
        Ok(())
    }
}

impl PayrollSettingsService {
    pub async fn list(db: &DatabaseConnection) -> Result<Vec<payroll_setting::Model>, AppError> {
        PayrollSettingRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// The set for `year`. There is no fallback to another year: that would
    /// calculate with the wrong rates without anyone noticing (TD-072).
    pub async fn for_year(
        db: &impl ConnectionTrait,
        year: i32,
    ) -> Result<payroll_setting::Model, AppError> {
        PayrollSettingRepo::find_by_year(db, year)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| {
                AppError::Validation(format!(
                    "No payroll rates for {year}. Add the year under Settings > Payroll first."
                ))
            })
    }

    /// Add a year by copying the closest one, preferably an earlier one. The
    /// user then checks the statutory amounts.
    pub async fn create_year(
        db: &DatabaseConnection,
        year: i32,
    ) -> Result<payroll_setting::Model, AppError> {
        if !(2000..=2100).contains(&year) {
            return Err(AppError::Validation("Invalid year".into()));
        }
        let sets = Self::list(db).await?;
        if sets.iter().any(|s| s.year == year) {
            return Err(AppError::Conflict(format!("Payroll rates for {year} already exist")));
        }
        let source = sets
            .iter()
            .rev()
            .find(|s| s.year < year)
            .or_else(|| sets.first())
            .ok_or_else(|| AppError::NotFound("Payroll settings not found".into()))?;

        let now = Utc::now().naive_utc();
        let mut copy = source.clone();
        copy.id = format!("payroll-settings-{year}");
        copy.year = year;
        copy.created_at = now;
        copy.updated_at = now;
        PayrollSettingRepo::create(db, copy.into_active_model().reset_all())
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update(
        db: &DatabaseConnection,
        year: i32,
        ahv_iv_eo_rate_employee: Decimal,
        ahv_iv_eo_rate_employer: Decimal,
        alv_rate_employee: Decimal,
        alv_rate_employer: Decimal,
        alv_salary_cap: Decimal,
        bvg_coordination_deduction: Decimal,
        bvg_entry_threshold: Decimal,
        bvg_min_insured_salary: Decimal,
        bvg_max_insured_salary: Decimal,
        bvg_rate_25_34: Decimal,
        bvg_rate_35_44: Decimal,
        bvg_rate_45_54: Decimal,
        bvg_rate_55_65: Decimal,
        bvg_risk_rate: Decimal,
        bvg_employer_share_pct: Decimal,
        nbu_rate_employee: Decimal,
        bu_rate_employer: Decimal,
        ktg_rate_employee: Decimal,
        ktg_rate_employer: Decimal,
        fak_rate_employer: Decimal,
        uvg_max_salary: Decimal,
        rules: PayrollRules,
        payment_bank_account_id: Option<String>,
        company_clearing_number: Option<String>,
    ) -> Result<payroll_setting::Model, AppError> {
        let mut set = Self::for_year(db, year).await?;
        let accrual = rules.thirteenth_accrual;
        if accrual == Some(true) {
            payroll_accrual::liability_account(db).await?;
        }
        rules.apply(&mut set)?;
        let now = Utc::now().naive_utc();

        let mut model: payroll_setting::ActiveModel = set.clone().into();
        model.ahv_allowance_year = Set(set.ahv_allowance_year);
        model.part_month_method = Set(set.part_month_method);
        model.bvg_part_month = Set(set.bvg_part_month);
        model.thirteenth_payment = Set(set.thirteenth_payment);
        model.thirteenth_month = Set(set.thirteenth_month);
        model.thirteenth_first_month = Set(set.thirteenth_first_month);
        model.ahv_iv_eo_rate_employee = Set(ahv_iv_eo_rate_employee);
        model.ahv_iv_eo_rate_employer = Set(ahv_iv_eo_rate_employer);
        model.alv_rate_employee = Set(alv_rate_employee);
        model.alv_rate_employer = Set(alv_rate_employer);
        model.alv_salary_cap = Set(alv_salary_cap);
        model.bvg_coordination_deduction = Set(bvg_coordination_deduction);
        model.bvg_entry_threshold = Set(bvg_entry_threshold);
        model.bvg_min_insured_salary = Set(bvg_min_insured_salary);
        model.bvg_max_insured_salary = Set(bvg_max_insured_salary);
        model.bvg_rate_25_34 = Set(bvg_rate_25_34);
        model.bvg_rate_35_44 = Set(bvg_rate_35_44);
        model.bvg_rate_45_54 = Set(bvg_rate_45_54);
        model.bvg_rate_55_65 = Set(bvg_rate_55_65);
        model.bvg_risk_rate = Set(bvg_risk_rate);
        model.bvg_employer_share_pct = Set(bvg_employer_share_pct);
        model.nbu_rate_employee = Set(nbu_rate_employee);
        model.bu_rate_employer = Set(bu_rate_employer);
        model.ktg_rate_employee = Set(ktg_rate_employee);
        model.ktg_rate_employer = Set(ktg_rate_employer);
        model.fak_rate_employer = Set(fak_rate_employer);
        model.uvg_max_salary = Set(uvg_max_salary);
        model.updated_at = Set(now);

        PayrollSettingRepo::update(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        PayrollSettingRepo::set_payment_account(db, payment_bank_account_id, company_clearing_number)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        if let Some(on) = accrual {
            PayrollSettingRepo::set_thirteenth_accrual(db, on)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Self::for_year(db, year).await
    }
}
