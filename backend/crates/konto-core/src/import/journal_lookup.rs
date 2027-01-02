//! Things a journal import needs that may not exist in the ledger yet.

use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{company_setting, fiscal_year, vat_rate};
use konto_db::repository::fiscal_year_repo::FiscalYearRepo;
use konto_db::repository::vat_rate_repo::VatRateRepo;
use sea_orm::{DatabaseConnection, EntityTrait, Set};
use uuid::Uuid;

use super::outcome::ImportOutcome;
use super::table::parse_amount;
use crate::services::fiscal_year_service::FiscalYearService;

fn db_err(e: sea_orm::DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub struct VatCodes(Vec<vat_rate::Model>);

impl VatCodes {
    pub async fn load(db: &DatabaseConnection) -> Result<Self, AppError> {
        Ok(Self(VatRateRepo::find_all(db).await.map_err(db_err)?))
    }

    /// Finds the rate for "UO81 (8.10%)". The percentage counts, not only the
    /// code: the same code with another rate gets an entry of its own.
    pub async fn ensure(
        &mut self,
        db: &DatabaseConnection,
        label: &str,
        out: &mut ImportOutcome,
    ) -> Result<String, AppError> {
        let code = label.split_whitespace().next().unwrap_or(label);
        let percent = label
            .split_once('(')
            .and_then(|(_, r)| parse_amount(r.trim_end_matches(')').trim_end_matches('%')));
        let same_rate = |v: &vat_rate::Model| percent.is_none_or(|p| p == v.rate);
        if let Some(v) = self.0.iter().find(|v| v.code == code && same_rate(v)) {
            return Ok(v.id.clone());
        }
        let Some(rate) = percent else {
            return Err(AppError::Validation(format!("unknown VAT code '{label}'")));
        };
        let taken = self.0.iter().any(|v| v.code == code);
        let new_code = if taken { format!("{code}-{}", rate.normalize()) } else { code.to_string() };
        if let Some(v) = self.0.iter().find(|v| v.code == new_code && same_rate(v)) {
            return Ok(v.id.clone());
        }
        let vat_type = if code.starts_with('V') { "input" } else { "output" };
        let model = vat_rate::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            code: Set(new_code.clone()),
            name: Set(format!("bexio {label}")),
            rate: Set(rate),
            vat_type: Set(vat_type.to_string()),
            vat_category: Set("standard".to_string()),
            is_active: Set(true),
            valid_from: Set(None),
            valid_to: Set(None),
            ..Default::default()
        };
        let created = VatRateRepo::create(db, model).await.map_err(db_err)?;
        out.note(format!("VAT code {new_code} ({} %) was missing and has been added", rate));
        let id = created.id.clone();
        self.0.push(created);
        Ok(id)
    }
}

pub struct FiscalYears {
    years: Vec<fiscal_year::Model>,
    start_month: u32,
}

impl FiscalYears {
    pub async fn load(db: &DatabaseConnection) -> Result<Self, AppError> {
        let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
        let start_month = settings.map_or(1, |s| s.fiscal_year_start_month);
        Ok(Self {
            years: FiscalYearRepo::find_all(db).await.map_err(db_err)?,
            start_month: start_month.clamp(1, 12) as u32,
        })
    }

    /// Creates the fiscal year around `date` when none covers it.
    pub async fn ensure(
        &mut self,
        db: &DatabaseConnection,
        date: NaiveDate,
        out: &mut ImportOutcome,
    ) -> Result<(), AppError> {
        if self.years.iter().any(|y| (y.start_date..=y.end_date).contains(&date)) {
            return Ok(());
        }
        let year = if date.month() >= self.start_month { date.year() } else { date.year() - 1 };
        let first = |y| NaiveDate::from_ymd_opt(y, self.start_month, 1);
        let (Some(start), Some(end)) = (first(year), first(year + 1).and_then(|d| d.pred_opt()))
        else {
            return Err(AppError::Validation(format!("invalid date {date}")));
        };
        if self.years.iter().any(|y| y.start_date <= end && y.end_date >= start) {
            return Err(AppError::Validation(format!("no fiscal year covers {date}")));
        }
        let name = if self.start_month == 1 { format!("FY {year}") } else { format!("FY {year}/{}", year + 1) };
        let created = FiscalYearService::create(db, &name, start, end).await?;
        out.note(format!("Fiscal year {name} was missing and has been added"));
        self.years.push(created);
        Ok(())
    }
}

/// Code and id of the ledger currency.
pub async fn ledger_currency(db: &DatabaseConnection) -> Result<(String, String), AppError> {
    let currency = konto_db::repository::currency_repo::CurrencyRepo::find_primary(db)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::Validation("No primary currency configured".to_string()))?;
    Ok((currency.code, currency.id))
}

