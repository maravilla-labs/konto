use chrono::Utc;
use konto_common::error::AppError;
use konto_common::enums::FiscalYearStatus;
use konto_common::enums::JournalStatus;
use konto_db::entities::{journal_entry, journal_line};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::fiscal_year_repo::FiscalYearRepo;
use konto_db::repository::journal_repo::JournalRepo;
use rust_decimal::Decimal;
use sea_orm::{ConnectionTrait, DatabaseConnection, Set};
use uuid::Uuid;

use super::books_service;

pub struct JournalService;

#[derive(Clone, Debug, serde::Deserialize)]
pub struct JournalLineInput {
    pub account_id: String,
    pub debit_amount: Decimal,
    pub credit_amount: Decimal,
    pub description: Option<String>,
    pub vat_rate_id: Option<String>,
}

impl JournalService {
    #[allow(clippy::too_many_arguments)]
    pub async fn list(
        db: &DatabaseConnection,
        page: u64,
        per_page: u64,
        search: Option<&str>,
        date_from: Option<&str>,
        date_to: Option<&str>,
        sort_by: Option<&str>,
        sort_order: Option<&str>,
    ) -> Result<(Vec<journal_entry::Model>, u64), AppError> {
        JournalRepo::find_entries_paginated(
            db, page, per_page, search, date_from, date_to, sort_by, sort_order,
        )
        .await
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn get_by_id(
        db: &impl ConnectionTrait,
        id: &str,
    ) -> Result<(journal_entry::Model, Vec<journal_line::Model>), AppError> {
        let entry = JournalRepo::find_entry_by_id(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Journal entry not found".to_string()))?;

        let lines = JournalRepo::find_lines_by_entry(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        Ok((entry, lines))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        db: &impl ConnectionTrait,
        date: chrono::NaiveDate,
        description: &str,
        reference: Option<String>,
        currency_id: Option<String>,
        exchange_rate: Option<Decimal>,
        created_by: Option<String>,
        lines: Vec<JournalLineInput>,
    ) -> Result<(journal_entry::Model, Vec<journal_line::Model>), AppError> {
        books_service::ensure_unlocked(db, date).await?;
        Self::write(db, date, description, reference, currency_id, exchange_rate, created_by, None, lines).await
    }

    /// The year's closing entry is dated its last day, locked or not.
    pub(super) async fn book_closing(
        db: &DatabaseConnection,
        date: chrono::NaiveDate,
        description: &str,
        reference: String,
        user_id: &str,
        lines: Vec<JournalLineInput>,
    ) -> Result<(), AppError> {
        let user = Some(user_id.to_string());
        let (entry, _) = Self::write(db, date, description, Some(reference), None, None, user, None, lines).await?;
        let mut model: journal_entry::ActiveModel = entry.into();
        model.status = Set(JournalStatus::Posted.to_string());
        JournalRepo::update_entry(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn write<C: ConnectionTrait>(
        db: &C,
        date: chrono::NaiveDate,
        description: &str,
        reference: Option<String>,
        currency_id: Option<String>,
        exchange_rate: Option<Decimal>,
        created_by: Option<String>,
        reverses_id: Option<String>,
        lines: Vec<JournalLineInput>,
    ) -> Result<(journal_entry::Model, Vec<journal_line::Model>), AppError> {
        // Validate debit = credit
        let total_debit: Decimal = lines.iter().map(|l| l.debit_amount).sum();
        let total_credit: Decimal = lines.iter().map(|l| l.credit_amount).sum();

        if total_debit != total_credit {
            return Err(AppError::Validation(format!(
                "Debits ({total_debit}) must equal credits ({total_credit})"
            )));
        }

        if lines.is_empty() {
            return Err(AppError::Validation("At least one journal line is required".to_string()));
        }

        for (i, line) in lines.iter().enumerate() {
            if line.debit_amount == Decimal::ZERO && line.credit_amount == Decimal::ZERO {
                return Err(AppError::Validation(format!(
                    "Line {}: debit or credit amount must be non-zero", i + 1
                )));
            }
            if line.debit_amount < Decimal::ZERO || line.credit_amount < Decimal::ZERO {
                return Err(AppError::Validation(format!(
                    "Line {}: amounts cannot be negative", i + 1
                )));
            }
            // Validate account exists and is active
            let account = AccountRepo::find_by_id(db, &line.account_id)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?
                .ok_or_else(|| AppError::Validation(format!(
                    "Line {}: account {} not found", i + 1, line.account_id
                )))?;
            if !account.is_active {
                return Err(AppError::Validation(format!(
                    "Line {}: account {} ({}) is inactive", i + 1, account.number, account.name
                )));
            }
        }

        // Validate date falls within an open fiscal year
        validate_fiscal_year(db, date).await?;

        let now = Utc::now().naive_utc();
        let entry_id = Uuid::new_v4().to_string();

        let entry_model = journal_entry::ActiveModel {
            id: Set(entry_id.clone()),
            date: Set(date),
            reference: Set(reference),
            description: Set(description.to_string()),
            status: Set(JournalStatus::Draft.to_string()),
            currency_id: Set(currency_id),
            exchange_rate: Set(exchange_rate),
            created_by: Set(created_by),
            bexio_id: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            posting_number: Set(None),
            posted_at: Set(None),
            posted_by: Set(None),
            reverses_id: Set(reverses_id),
        };

        let entry = JournalRepo::create_entry(db, entry_model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut created_lines = Vec::new();
        for line in lines {
            // debit/credit amounts are always in the base (ledger) currency. When the
            // entry carries an exchange rate (foreign-currency invoice/payment/exchange),
            // derive each line's original face-value amount for informational display —
            // one rate per entry matches how a single transaction is actually booked.
            let (currency_amount, base_currency_amount) = match exchange_rate {
                Some(rate) if rate != Decimal::ZERO => {
                    let base_amount = if line.debit_amount > Decimal::ZERO {
                        line.debit_amount
                    } else {
                        line.credit_amount
                    };
                    (Some(base_amount / rate), Some(base_amount))
                }
                _ => (None, None),
            };

            let line_model = journal_line::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                journal_entry_id: Set(entry_id.clone()),
                account_id: Set(line.account_id),
                debit_amount: Set(line.debit_amount),
                credit_amount: Set(line.credit_amount),
                description: Set(line.description),
                vat_rate_id: Set(line.vat_rate_id),
                currency_amount: Set(currency_amount),
                base_currency_amount: Set(base_currency_amount),
            };

            let created = JournalRepo::create_line(db, line_model)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
            created_lines.push(created);
        }

        Ok((entry, created_lines))
    }

    pub async fn post_entry(
        db: &impl ConnectionTrait,
        id: &str,
    ) -> Result<journal_entry::Model, AppError> {
        Self::post_entry_as(db, id, None).await
    }

    /// Posts and notes who did; without a user it is whoever wrote the entry.
    pub async fn post_entry_as<C: ConnectionTrait>(
        db: &C,
        id: &str,
        user_id: Option<&str>,
    ) -> Result<journal_entry::Model, AppError> {
        let entry = JournalRepo::find_entry_by_id(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Journal entry not found".to_string()))?;

        if entry.status != JournalStatus::Draft.as_str() {
            return Err(AppError::Validation(format!(
                "Cannot post entry with status '{}'",
                entry.status
            )));
        }

        // Validate posting date is in an open fiscal year
        validate_fiscal_year(db, entry.date).await?;
        super::vat_filing::tag_late(db, &entry.id, entry.date).await?;
        books_service::ensure_unlocked(db, entry.date).await?;

        let mut model: journal_entry::ActiveModel = entry.into();
        model.posted_by = Set(user_id.map(str::to_string));
        model.status = Set(JournalStatus::Posted.to_string());
        tracing::info!(journal_id = %id, action = "posted", "Journal entry posted");
        model.updated_at = Set(Utc::now().naive_utc());

        JournalRepo::update_entry(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn bulk_post(
        db: &DatabaseConnection,
        entry_ids: Option<Vec<String>>,
        all_drafts: bool,
        user_id: Option<&str>,
    ) -> Result<u32, AppError> {
        let entries = if all_drafts {
            JournalRepo::find_all_by_status(db, JournalStatus::Draft.as_str())
                .await
                .map_err(|e| AppError::Database(e.to_string()))?
        } else {
            let ids = entry_ids.unwrap_or_default();
            let mut entries = Vec::new();
            for id in &ids {
                if let Some(entry) = JournalRepo::find_entry_by_id(db, id)
                    .await
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .filter(|e| e.status == JournalStatus::Draft.as_str())
                {
                    entries.push(entry);
                }
            }
            entries
        };

        let mut posted = 0u32;
        for entry in entries {
            validate_fiscal_year(db, entry.date).await?;
            super::vat_filing::tag_late(db, &entry.id, entry.date).await?;
            books_service::ensure_unlocked(db, entry.date).await?;
            let mut model: journal_entry::ActiveModel = entry.into();
            model.posted_by = Set(user_id.map(str::to_string));
            model.status = Set(JournalStatus::Posted.to_string());
            model.updated_at = Set(Utc::now().naive_utc());
            JournalRepo::update_entry(db, model)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
            posted += 1;
        }

        Ok(posted)
    }
}

/// Validate that the given date falls within an open fiscal year.
pub(super) async fn validate_fiscal_year(
    db: &impl ConnectionTrait,
    date: chrono::NaiveDate,
) -> Result<(), AppError> {
    let (years, _) = FiscalYearRepo::find_paginated(db, 1, 100, None)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

    // If no fiscal years defined, allow any date (initial setup)
    if years.is_empty() {
        return Ok(());
    }

    // Years may overlap in older books: one closed year holding the date locks it.
    let holding: Vec<_> = years.iter().filter(|fy| date >= fy.start_date && date <= fy.end_date).collect();
    if let Some(fy) = holding.iter().find(|fy| fy.status == FiscalYearStatus::Closed.as_str()) {
        return Err(AppError::Validation(format!(
            "Posting period is closed: {} ({} to {})",
            fy.name, fy.start_date, fy.end_date
        )));
    }
    if !holding.is_empty() {
        return Ok(());
    }

    Err(AppError::Validation(format!(
        "No fiscal year found for date {}",
        date
    )))
}
