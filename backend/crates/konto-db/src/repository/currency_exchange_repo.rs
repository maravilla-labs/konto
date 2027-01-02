use sea_orm::*;

use crate::entities::currency_exchange::{self, Entity as CurrencyExchangeEntity};
use crate::entities::journal_line::{self, Entity as JournalLineEntity};

pub struct CurrencyExchangeRepo;

impl CurrencyExchangeRepo {
    pub async fn find_paginated(
        db: &DatabaseConnection,
        page: u64,
        per_page: u64,
    ) -> Result<(Vec<currency_exchange::Model>, u64), DbErr> {
        let query = CurrencyExchangeEntity::find().order_by_desc(currency_exchange::Column::Date);
        let paginator = query.paginate(db, per_page);
        let total = paginator.num_items().await?;
        let items = paginator.fetch_page(page.saturating_sub(1)).await?;
        Ok((items, total))
    }

    pub async fn create(
        db: &DatabaseConnection,
        model: currency_exchange::ActiveModel,
    ) -> Result<currency_exchange::Model, DbErr> {
        model.insert(db).await
    }

    /// What a bank account's ledger account holds in its own currency, and what
    /// that stands at in the books, from the lines that say both. Reversed
    /// entries and their reversals cancel out.
    pub async fn foreign_balance(
        db: &DatabaseConnection,
        gl_account_id: &str,
        as_of_date: chrono::NaiveDate,
    ) -> Result<(rust_decimal::Decimal, rust_decimal::Decimal), DbErr> {
        use crate::entities::journal_entry;
        use konto_common::enums::JournalStatus;

        let lines = JournalLineEntity::find()
            .filter(journal_line::Column::AccountId.eq(gl_account_id))
            .filter(journal_line::Column::CurrencyAmount.is_not_null())
            .inner_join(journal_entry::Entity)
            .filter(journal_entry::Column::Date.lte(as_of_date))
            .filter(journal_entry::Column::Status.is_in([
                JournalStatus::Posted.as_str(),
                JournalStatus::Reversed.as_str(),
            ]))
            .all(db)
            .await?;

        let mut currency = rust_decimal::Decimal::ZERO;
        let mut base = rust_decimal::Decimal::ZERO;
        for line in lines {
            if let (Some(amount), Some(booked)) = (line.currency_amount, line.base_currency_amount) {
                let sign = if line.debit_amount > rust_decimal::Decimal::ZERO {
                    rust_decimal::Decimal::ONE
                } else {
                    -rust_decimal::Decimal::ONE
                };
                currency += sign * amount;
                base += sign * booked;
            }
        }
        Ok((currency.round_dp(2), base.round_dp(2)))
    }
}
