//! The exchange rate of a document in another currency than the books.
use konto_core::services::document_rate::{Lookup, Rate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct RateRequest {
    /// Books currency per 1 unit of the document's currency. Left out, the rate
    /// of the document date is taken.
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
}

/// A document, with the rate it is booked at if it is in another currency.
#[derive(Debug, Serialize, ToSchema)]
pub struct WithRate<T> {
    #[serde(flatten)]
    pub document: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
    /// The day the rate is of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_date: Option<String>,
    /// `manual`, `invoice` (that of the corrected invoice) or where it came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_source: Option<String>,
}

impl<T> WithRate<T> {
    pub fn new(document: T, rate: Option<Rate>) -> Self {
        Self {
            document,
            exchange_rate: rate.as_ref().map(|r| r.rate),
            rate_date: rate.as_ref().map(|r| r.date.to_string()),
            rate_source: rate.map(|r| r.source),
        }
    }

    /// A document read later: only the booked rate is known.
    pub fn booked(document: T, exchange_rate: Option<Decimal>) -> Self {
        Self { document, exchange_rate, rate_date: None, rate_source: None }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RateForDateQuery {
    pub currency_id: String,
    /// The document date, YYYY-MM-DD.
    pub date: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RateForDateResponse {
    /// False in the books currency.
    pub needed: bool,
    pub currency: Option<String>,
    pub base_currency: Option<String>,
    /// Empty when no rate may be used by itself: a person has to give one.
    #[schema(value_type = Option<String>)]
    pub rate: Option<Decimal>,
    pub rate_date: Option<String>,
    pub source: Option<String>,
    /// A stored rate too old to use by itself.
    #[schema(value_type = Option<String>)]
    pub outdated_rate: Option<Decimal>,
    pub outdated_date: Option<String>,
}

impl From<Option<Lookup>> for RateForDateResponse {
    fn from(found: Option<Lookup>) -> Self {
        let needed = found.is_some();
        let (currency, base_currency, usable, outdated) = match found {
            Some(l) => (Some(l.currency), Some(l.base), l.usable, l.outdated),
            None => (None, None, None, None),
        };
        Self {
            needed,
            currency,
            base_currency,
            rate: usable.as_ref().map(|r| r.rate),
            rate_date: usable.as_ref().map(|r| r.date.to_string()),
            source: usable.map(|r| r.source),
            outdated_rate: outdated.as_ref().map(|r| r.rate),
            outdated_date: outdated.map(|r| r.date.to_string()),
        }
    }
}
