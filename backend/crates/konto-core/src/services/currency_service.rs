use konto_common::error::AppError;
use konto_db::entities::{currency, dunning_level, journal_entry};
use konto_db::repository::currency_repo::CurrencyRepo;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DbErr, EntityTrait, PaginatorTrait, QueryFilter,
    Set, TransactionTrait,
};
use uuid::Uuid;

pub struct CurrencyService;

/// Some choices are made once, before the first entry.
pub(super) async fn ensure_not_booked<C: ConnectionTrait>(db: &C, what: &str) -> Result<(), AppError> {
    let entries = journal_entry::Entity::find().count(db).await;
    match entries.map_err(|e| AppError::Database(e.to_string()))? {
        0 => Ok(()),
        _ => Err(AppError::Validation(format!(
            "{what} cannot be changed any more, because there are journal entries"
        ))),
    }
}

impl CurrencyService {
    /// Makes this the currency of the books. Amounts in the ledger are not
    /// converted, so it is fixed as soon as there is an entry.
    pub async fn set_ledger_currency<C: ConnectionTrait + TransactionTrait>(
        db: &C, id: &str) -> Result<(), AppError> {
        let db_err = |e: DbErr| AppError::Database(e.to_string());
        let wanted = CurrencyRepo::find_by_id(db, id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| AppError::Validation("Unknown currency".into()))?;
        if wanted.is_primary {
            return Ok(());
        }
        ensure_not_booked(db, "The currency of the books").await?;
        let txn = db.begin().await.map_err(db_err)?;
        let old = currency::Entity::find().filter(currency::Column::IsPrimary.eq(true));
        for old in old.all(&txn).await.map_err(db_err)? {
            // The texts of the reminders name the fee with its currency.
            for level in dunning_level::Entity::find().all(&txn).await.map_err(db_err)? {
                let text = level.body_template.replace(&old.code, &wanted.code);
                let mut level: dunning_level::ActiveModel = level.into();
                level.body_template = Set(text);
                level.update(&txn).await.map_err(db_err)?;
            }
            let mut old: currency::ActiveModel = old.into();
            old.is_primary = Set(false);
            old.update(&txn).await.map_err(db_err)?;
        }
        let mut wanted: currency::ActiveModel = wanted.into();
        wanted.is_primary = Set(true);
        wanted.update(&txn).await.map_err(db_err)?;
        txn.commit().await.map_err(db_err)
    }

    pub async fn list(db: &DatabaseConnection) -> Result<Vec<currency::Model>, AppError> {
        CurrencyRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn create(
        db: &DatabaseConnection,
        code: &str,
        name: &str,
        symbol: &str,
    ) -> Result<currency::Model, AppError> {
        let model = currency::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            code: Set(code.to_string()),
            name: Set(name.to_string()),
            symbol: Set(symbol.to_string()),
            is_primary: Set(false),
            default_bank_account_id: Set(None),
        };
        CurrencyRepo::create(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn update(
        db: &DatabaseConnection,
        id: &str,
        code: &str,
        name: &str,
        symbol: &str,
        default_bank_account_id: Option<String>,
    ) -> Result<currency::Model, AppError> {
        let existing = CurrencyRepo::find_by_id(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Currency not found".into()))?;

        if existing.is_primary && existing.code != code {
            ensure_not_booked(db, "The currency of the books").await?;
        }
        let mut model: currency::ActiveModel = existing.into();
        model.code = Set(code.to_string());
        model.name = Set(name.to_string());
        model.symbol = Set(symbol.to_string());
        model.default_bank_account_id = Set(default_bank_account_id);

        CurrencyRepo::update(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }
}
