//! Official exchange rates, fetched by date. A country has one source; others
//! (such as the monthly rates of the German finance ministry) are added here.
//! Only a date is sent out, nothing about the books.
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::Duration;

use chrono::{Datelike, NaiveDate};
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use rust_decimal::Decimal;

/// The rates of the Federal Office for Customs and Border Security, which the
/// Federal Tax Administration names for VAT (Art. 45 MWSTV).
const BAZG_URL: &str = "https://www.backend-rates.bazg.admin.ch/api";

static URL: RwLock<Option<String>> = RwLock::new(None);

/// Lets this program ask the official sources. Until then nothing is fetched.
/// `KONTO_RATES_URL` replaces the address, `off` keeps it switched off.
pub fn enable() {
    let url = std::env::var("KONTO_RATES_URL").unwrap_or_else(|_| BAZG_URL.to_string());
    set_url((url != "off").then_some(url));
}

pub fn set_url(url: Option<String>) {
    *URL.write().unwrap_or_else(|e| e.into_inner()) = url;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OfficialRate {
    /// The rate of the day for selling foreign currency.
    SwissDaily,
    /// The average of the month.
    SwissMonthly,
}

impl OfficialRate {
    /// The source that fits the country and the books currency, if one is known.
    pub fn of(jurisdiction: &str, base: &str, method: Option<&str>) -> Option<Self> {
        if !matches!(jurisdiction, "CH" | "LI") || base != "CHF" {
            return None;
        }
        Some(if method == Some("monthly") { Self::SwissMonthly } else { Self::SwissDaily })
    }

    /// What is stored beside a rate from this source.
    pub fn label(self) -> &'static str {
        match self {
            Self::SwissDaily => "BAZG daily",
            Self::SwissMonthly => "BAZG monthly",
        }
    }

    /// The date under which the rate that applies on `date` is stored.
    pub fn period(self, date: NaiveDate) -> NaiveDate {
        match self {
            Self::SwissDaily => date,
            Self::SwissMonthly => date.with_day(1).unwrap_or(date),
        }
    }

    /// Books currency per unit of every listed currency. `None` when the source
    /// is not reachable or has no rates for the date.
    pub async fn fetch(self, date: NaiveDate) -> Option<HashMap<String, Decimal>> {
        let base = URL.read().unwrap_or_else(|e| e.into_inner()).clone()?;
        let (url, expected) = match self {
            Self::SwissDaily => (
                format!("{base}/xmldaily?d={}", date.format("%Y%m%d")),
                date.format("%d.%m.%Y").to_string(),
            ),
            Self::SwissMonthly => (
                format!("{base}/xmlavgmonth?j={}&m={:02}", date.year(), date.month()),
                date.format("%Y-%m").to_string(),
            ),
        };
        let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
        let answer = client.get(url).send().await.and_then(|r| r.error_for_status());
        let body = match answer {
            Ok(response) => response.text().await.ok()?,
            Err(e) => {
                tracing::warn!("No official exchange rates: {e}");
                return None;
            }
        };
        parse(&body, &expected)
    }
}

/// Reads the daily and the monthly list. `expected` must be among the days or be
/// the month the list is for, so that rates of another time are never taken.
fn parse(xml: &str, expected: &str) -> Option<HashMap<String, Decimal>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let (mut rates, mut fits) = (HashMap::new(), false);
    let (mut tag, mut code, mut units, mut price) = (Vec::new(), None, None, None);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                tag = e.local_name().as_ref().to_vec();
                if tag == b"devise" {
                    let attr = e.try_get_attribute("code").ok()??;
                    code = Some(attr.unescape_value().ok()?.to_uppercase());
                    (units, price) = (None, None);
                }
            }
            Event::Text(text) => {
                let text = text.unescape().ok()?;
                match tag.as_slice() {
                    b"gueltigkeit" | b"monat" => fits = text.split(',').any(|d| d.trim() == expected),
                    b"waehrung" => units = text.split_whitespace().next().and_then(|u| u.parse::<Decimal>().ok()),
                    b"kurs" => price = text.parse::<Decimal>().ok(),
                    _ => {}
                }
            }
            Event::End(e) => {
                tag.clear();
                if e.local_name().as_ref() == b"devise" {
                    if let (Some(code), Some(units), Some(price)) = (code.take(), units, price) {
                        if units > Decimal::ZERO && price > Decimal::ZERO {
                            rates.insert(code, (price / units).round_dp(8));
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    (fits && !rates.is_empty()).then_some(rates)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAILY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<wechselkurse xmlns="https://www.backend-rates.bazg.admin.ch/xmldaily">
  <datum>16.01.2026</datum>
  <gueltigkeit>17.01.2026,18.01.2026,19.01.2026</gueltigkeit>
  <devise code="eur"><waehrung>1 EUR</waehrung><kurs>0.94144</kurs></devise>
  <devise code="jpy"><waehrung>100 JPY</waehrung><kurs>0.51330</kurs></devise>
</wechselkurse>"#;

    #[test]
    fn reads_rates_per_unit_of_the_asked_day_only() {
        let rates = parse(DAILY, "18.01.2026").unwrap();
        assert_eq!(rates["EUR"], "0.94144".parse().unwrap());
        assert_eq!(rates["JPY"], "0.005133".parse().unwrap());
        assert!(parse(DAILY, "20.01.2026").is_none());
    }

    #[test]
    fn swiss_rates_only_for_swiss_books_in_francs() {
        assert_eq!(OfficialRate::of("CH", "CHF", None), Some(OfficialRate::SwissDaily));
        assert_eq!(OfficialRate::of("LI", "CHF", Some("monthly")), Some(OfficialRate::SwissMonthly));
        assert_eq!(OfficialRate::of("DE", "EUR", None), None);
        assert_eq!(OfficialRate::of("CH", "EUR", None), None);
    }
}
