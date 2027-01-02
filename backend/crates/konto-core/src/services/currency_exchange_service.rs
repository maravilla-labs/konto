use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::currency_exchange;
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::currency_exchange_repo::CurrencyExchangeRepo;
use konto_db::repository::journal_repo::JournalRepo;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, Set};
use uuid::Uuid;

use super::default_account_service::DefaultAccountService;
use super::document_rate;
use super::exchange_rate_service::ExchangeRateService;
use super::journal_service::{JournalLineInput, JournalService};

pub struct CurrencyExchangeService;

impl CurrencyExchangeService {
    pub async fn list(
        db: &DatabaseConnection,
        page: u64,
        per_page: u64,
    ) -> Result<(Vec<currency_exchange::Model>, u64), AppError> {
        CurrencyExchangeRepo::find_paginated(db, page, per_page)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// Record a transfer between two of the company's bank accounts. `from_amount`
    /// left the one, `to_amount` arrived in the other, each in that account's
    /// currency. A gain or loss is realized when money arrives in the books
    /// currency; otherwise it keeps the value it left with.
    #[allow(clippy::too_many_arguments)]
    pub async fn record_transfer(
        db: &DatabaseConnection,
        from_bank_account_id: &str,
        to_bank_account_id: &str,
        from_amount: Decimal,
        to_amount: Decimal,
        date: NaiveDate,
        notes: Option<String>,
        user_id: &str,
    ) -> Result<currency_exchange::Model, AppError> {
        if from_amount <= Decimal::ZERO || to_amount <= Decimal::ZERO {
            return Err(AppError::Validation(
                "Transfer amounts must be positive".to_string(),
            ));
        }
        if from_bank_account_id == to_bank_account_id {
            return Err(AppError::Validation(
                "Source and destination accounts must differ".to_string(),
            ));
        }

        let from_account = BankAccountRepo::find_by_id(db, from_bank_account_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Source bank account not found".to_string()))?;
        let to_account = BankAccountRepo::find_by_id(db, to_bank_account_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Destination bank account not found".to_string()))?;

        let from_gl = from_account
            .account_id
            .clone()
            .ok_or_else(|| AppError::Validation("Source bank account has no linked ledger account".to_string()))?;
        let to_gl = to_account
            .account_id
            .clone()
            .ok_or_else(|| AppError::Validation("Destination bank account has no linked ledger account".to_string()))?;

        let base = ExchangeRateService::base_currency(db).await?.id;
        let from_currency = from_account.currency_id.clone().unwrap_or_else(|| base.clone());
        let to_currency = to_account.currency_id.clone().unwrap_or_else(|| base.clone());
        let book_value_removed = match from_currency == base {
            true => from_amount,
            false => book_value(db, &from_gl, &from_currency, from_amount, date).await?,
        };
        let received = if to_currency == base { to_amount } else { book_value_removed };
        let diff = (received - book_value_removed).round_dp(2);

        let description = format!("Currency exchange: {} → {}", from_account.name, to_account.name);

        let mut lines = vec![
            JournalLineInput {
                account_id: to_gl.clone(),
                debit_amount: received,
                credit_amount: Decimal::ZERO,
                description: Some(description.clone()),
                vat_rate_id: None,
            },
            JournalLineInput {
                account_id: from_gl.clone(),
                debit_amount: Decimal::ZERO,
                credit_amount: book_value_removed,
                description: Some(description.clone()),
                vat_rate_id: None,
            },
        ];

        if diff > Decimal::ZERO {
            let fx_gain = DefaultAccountService::get_by_key(db, "fx_gain_account")
                .await?
                .and_then(|d| d.account_id)
                .ok_or_else(|| AppError::Validation("fx_gain_account not configured".to_string()))?;
            lines.push(JournalLineInput {
                account_id: fx_gain,
                debit_amount: Decimal::ZERO,
                credit_amount: diff,
                description: Some("Realized FX gain".to_string()),
                vat_rate_id: None,
            });
        } else if diff < Decimal::ZERO {
            let fx_loss = DefaultAccountService::get_by_key(db, "fx_loss_account")
                .await?
                .and_then(|d| d.account_id)
                .ok_or_else(|| AppError::Validation("fx_loss_account not configured".to_string()))?;
            lines.push(JournalLineInput {
                account_id: fx_loss,
                debit_amount: diff.abs(),
                credit_amount: Decimal::ZERO,
                description: Some("Realized FX loss".to_string()),
                vat_rate_id: None,
            });
        }

        // The two legs are not at one rate, so each says its own foreign amount.
        let currency_id = match from_currency == base {
            true => to_currency.clone(),
            false => from_currency.clone(),
        };
        let (entry, created_lines) = JournalService::create(
            db,
            date,
            &description,
            None,
            Some(currency_id),
            None,
            Some(user_id.to_string()),
            lines,
        )
        .await?;

        JournalService::post_entry(db, &entry.id).await?;

        let legs = [
            (&from_gl, &from_currency, from_amount, book_value_removed),
            (&to_gl, &to_currency, to_amount, received),
        ];
        for (gl, currency, amount, value) in legs {
            if *currency == base {
                continue;
            }
            if let Some(line) = created_lines.iter().find(|l| l.account_id == *gl) {
                let mut model: konto_db::entities::journal_line::ActiveModel = line.clone().into();
                model.currency_amount = Set(Some(amount));
                model.base_currency_amount = Set(Some(value));
                JournalRepo::update_line(db, model)
                    .await
                    .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }

        let now = Utc::now().naive_utc();
        let record = currency_exchange::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            from_bank_account_id: Set(from_bank_account_id.to_string()),
            to_bank_account_id: Set(to_bank_account_id.to_string()),
            from_amount: Set(from_amount),
            to_amount: Set(to_amount),
            date: Set(date),
            journal_entry_id: Set(entry.id),
            notes: Set(notes),
            created_at: Set(now),
            updated_at: Set(now),
        };

        CurrencyExchangeRepo::create(db, record)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }
}

/// What `amount` of a foreign account stands at in the books: its share of the
/// booked value. Money the books know no rate for takes the rate of the day.
async fn book_value(
    db: &DatabaseConnection,
    ledger: &str,
    currency_id: &str,
    amount: Decimal,
    date: NaiveDate,
) -> Result<Decimal, AppError> {
    let (held, value) = CurrencyExchangeRepo::foreign_balance(db, ledger, date)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    let known = held.max(Decimal::ZERO).min(amount);
    let mut removed = if known.is_zero() { Decimal::ZERO } else { (value * known / held).round_dp(2) };
    let rest = amount - known;
    if !rest.is_zero() {
        let rate = document_rate::resolve(db, Some(currency_id), date, None).await?;
        removed += (rest * rate.map_or(Decimal::ONE, |r| r.rate)).round_dp(2);
    }
    Ok(removed)
}
