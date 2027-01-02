//! The exchange rate a document is booked at: a rate given by a person, else one
//! entered for that date, else the official one, else a stored one that is only a
//! few days older. An older rate is never used by itself.
use chrono::{Days, NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::{company_setting, currency, exchange_rate, journal_entry};
use rust_decimal::Decimal;
use sea_orm::*;
use uuid::Uuid;

use super::exchange_rate_service::ExchangeRateService;
use super::official_rates::OfficialRate;
use super::read_only;

/// A stored rate may be this much older than the document.
pub const MAX_AGE_DAYS: u64 = 7;
const ECB: &str = "ECB";

#[derive(Clone, Debug, PartialEq)]
pub struct Rate {
    /// Books currency per unit of the document currency.
    pub rate: Decimal,
    pub date: NaiveDate,
    /// `manual`, or where it came from.
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct Lookup {
    pub currency: String,
    pub base: String,
    pub usable: Option<Rate>,
    /// The latest stored rate when none may be used by itself.
    pub outdated: Option<Rate>,
}

impl Lookup {
    pub fn missing(&self, date: NaiveDate) -> AppError {
        let older = self.outdated.as_ref().map_or(String::new(), |r| {
            format!(" The latest stored one is from {} and is too old to use by itself.", r.date)
        });
        AppError::Refused {
            code: "rate_missing",
            message: format!(
                "No exchange rate for {} on {date}.{older} Give the rate ({} per 1 {}) as exchange_rate, \
                 or enter it under exchange rates.",
                self.currency, self.base, self.currency
            ),
        }
    }
}

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

struct Books {
    base: currency::Model,
    official: Option<OfficialRate>,
}

async fn books(db: &impl ConnectionTrait) -> Result<Books, AppError> {
    let base = ExchangeRateService::base_currency(db).await?;
    let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
    let official = settings.and_then(|s| {
        OfficialRate::of(&s.jurisdiction, &base.code, s.exchange_rate_method.as_deref())
    });
    Ok(Books { base, official })
}

async fn rows(db: &impl ConnectionTrait, from: &str, to: &str, date: NaiveDate) -> Result<Vec<exchange_rate::Model>, AppError> {
    use exchange_rate::Column;
    exchange_rate::Entity::find()
        .filter(Column::FromCurrencyId.eq(from))
        .filter(Column::ToCurrencyId.eq(to))
        .filter(Column::ValidDate.lte(date))
        .order_by_desc(Column::ValidDate)
        .order_by_desc(Column::UpdatedAt)
        .limit(60)
        .all(db)
        .await
        .map_err(db_err)
}

fn rate_of(row: &exchange_rate::Model) -> Rate {
    Rate {
        rate: row.rate,
        date: row.valid_date,
        source: row.source.clone().unwrap_or_else(|| "manual".into()),
    }
}

/// Entered by a person for exactly this date.
fn entered(row: &exchange_rate::Model, date: NaiveDate, official: Option<OfficialRate>) -> bool {
    let by_hand = row.source.as_deref().is_none_or(|s| s != ECB && !s.starts_with("BAZG"));
    row.valid_date == date && (official.is_none() || by_hand)
}

fn published(row: &exchange_rate::Model, date: NaiveDate, official: Option<OfficialRate>) -> bool {
    official.is_some_and(|o| row.valid_date == o.period(date) && row.source.as_deref() == Some(o.label()))
}

/// What is stored, without asking anybody. `None` for the books currency.
pub async fn stored(
    db: &impl ConnectionTrait,
    currency_id: Option<&str>,
    date: NaiveDate,
) -> Result<Option<Lookup>, AppError> {
    let Some(currency_id) = currency_id else { return Ok(None) };
    let books = books(db).await?;
    if currency_id == books.base.id {
        return Ok(None);
    }
    let code = currency::Entity::find_by_id(currency_id)
        .one(db)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::NotFound("Currency not found".into()))?
        .code;
    let rows = rows(db, currency_id, &books.base.id, date).await?;
    let oldest = date.checked_sub_days(Days::new(MAX_AGE_DAYS)).unwrap_or(date);
    // A European reference rate is not one the Swiss VAT accepts.
    let recent = |r: &&exchange_rate::Model| {
        r.valid_date >= oldest && !(books.official.is_some() && r.source.as_deref() == Some(ECB))
    };
    let usable = rows.iter().find(|r| entered(r, date, books.official))
        .or_else(|| rows.iter().find(|r| published(r, date, books.official)))
        .or_else(|| rows.iter().find(recent))
        .map(rate_of);
    let outdated = usable.is_none().then(|| rows.first().map(rate_of)).flatten();
    Ok(Some(Lookup { currency: code, base: books.base.code, usable, outdated }))
}

/// Fetches the official rates for the date unless there is a rate for it already.
/// Do this before a transaction: it may go out to the network.
pub async fn ensure(db: &DatabaseConnection, currency_id: Option<&str>, date: NaiveDate) -> Result<(), AppError> {
    // A read-only Konto asks nobody and shows what it has.
    let Some(currency_id) = currency_id.filter(|_| !read_only::is_on()) else { return Ok(()) };
    let books = books(db).await?;
    let Some(official) = books.official.filter(|_| currency_id != books.base.id) else { return Ok(()) };
    let rows = rows(db, currency_id, &books.base.id, date).await?;
    if rows.iter().any(|r| entered(r, date, books.official) || published(r, date, books.official)) {
        return Ok(());
    }
    store_official(db, official, &books.base.id, date).await?;
    Ok(())
}

/// Stores the official rates of all set up currencies; how many there were.
pub(super) async fn store_official(
    db: &DatabaseConnection,
    official: OfficialRate,
    base_id: &str,
    date: NaiveDate,
) -> Result<usize, AppError> {
    let Some(rates) = official.fetch(date).await else { return Ok(0) };
    let (valid, label) = (official.period(date), official.label());
    let mut count = 0;
    for from in currency::Entity::find().all(db).await.map_err(db_err)? {
        let Some(rate) = rates.get(&from.code).filter(|_| from.id != base_id) else { continue };
        use exchange_rate::Column;
        let existing = exchange_rate::Entity::find()
            .filter(Column::FromCurrencyId.eq(&from.id))
            .filter(Column::ToCurrencyId.eq(base_id))
            .filter(Column::ValidDate.eq(valid))
            .filter(Column::Source.eq(label))
            .one(db)
            .await
            .map_err(db_err)?;
        if existing.is_none() {
            let source = Some(label.to_string());
            let now = Utc::now().naive_utc();
            exchange_rate::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                from_currency_id: Set(from.id),
                to_currency_id: Set(base_id.to_string()),
                rate: Set(*rate),
                valid_date: Set(valid),
                source: Set(source),
                created_at: Set(now),
                updated_at: Set(now),
            }
            .insert(db)
            .await
            .map_err(db_err)?;
        }
        count += 1;
    }
    Ok(count)
}

/// The rate a booked document stands at. `None` only for the books currency: a
/// foreign amount without a rate is refused, never taken one for one.
pub async fn booked(
    db: &impl ConnectionTrait,
    entry_id: Option<&str>,
    currency_id: Option<&str>,
    date: NaiveDate,
) -> Result<Option<Decimal>, AppError> {
    if let Some(id) = entry_id {
        let entry = journal_entry::Entity::find_by_id(id).one(db).await.map_err(db_err)?;
        if let Some(rate) = entry.and_then(|e| e.exchange_rate) {
            return Ok(Some(rate));
        }
    }
    match stored(db, currency_id, date).await? {
        None => Ok(None),
        Some(found) => match &found.usable {
            Some(rate) => Ok(Some(rate.rate)),
            None => Err(found.missing(date)),
        },
    }
}

/// The rate to show for a document of this date.
pub async fn lookup(db: &DatabaseConnection, currency_id: Option<&str>, date: NaiveDate) -> Result<Option<Lookup>, AppError> {
    ensure(db, currency_id, date).await?;
    stored(db, currency_id, date).await
}

/// The rate to book a document with. `None` for the books currency.
pub async fn resolve(
    db: &DatabaseConnection,
    currency_id: Option<&str>,
    date: NaiveDate,
    given: Option<Decimal>,
) -> Result<Option<Rate>, AppError> {
    if let Some(rate) = given {
        if rate <= Decimal::ZERO {
            return Err(AppError::Validation("The exchange rate must be positive".into()));
        }
        let foreign = stored(db, currency_id, date).await?.is_some();
        return Ok(foreign.then(|| Rate { rate, date, source: "manual".into() }));
    }
    match lookup(db, currency_id, date).await? {
        None => Ok(None),
        Some(found) => match &found.usable {
            Some(rate) => Ok(Some(rate.clone())),
            None => Err(found.missing(date)),
        },
    }
}
