//! Amounts and dates of a call become plain values once, before anything is
//! checked. Only these go on, so what was checked is what is sent.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::{Value, json};

/// Must be more than zero.
const POSITIVE: [&str; 6] = ["amount", "actual_base_amount", "from_amount", "to_amount", "exchange_rate", "settles"];
/// May be zero, such as the empty side of a journal line.
const NOT_NEGATIVE: [&str; 23] = [
    "total", "new_total", "expected_total", "debit_amount", "credit_amount", "discount_percent", "discount_pct", "budget_amount", "soft_budget_amount",
    "hard_budget_amount", "budget_hours", "soft_budget_hours", "hard_budget_hours", "estimated_hours", "hourly_rate",
    "default_rate", "rate", "flat_rate_total", "flat_rate_percentage", "flat_amount", "travel_distance", "travel_flat_rate",
    "total_net",
];
/// May be negative: a line that takes something off the invoice, money that went
/// out of the bank.
const ANY: [&str; 13] = [
    "bank_amount",
    "quantity", "unit_price", "vat_owed", "total_consideration", "supplies_to_foreign", "supplies_abroad",
    "transfer_notification", "supplies_exempt", "reduction_of_consideration", "various_deduction", "subsidies", "donations",
];
/// Besides those that end in `_date`.
const DATES: [&str; 14] = [
    "date", "as_of", "from_date", "to_date", "date_from", "date_to", "valid_from", "valid_to", "valid_until", "date_of_birth",
    "employment_start", "employment_end", "period_start", "period_end",
];

pub fn is_date(name: &str, schema: &Value) -> bool {
    schema["type"] == "string"
        && (DATES.contains(&name) || name.ends_with("_date")
            || schema["description"].as_str().is_some_and(|about| about.contains("YYYY-MM-DD")))
}

fn is_amount(name: &str) -> bool {
    POSITIVE.iter().chain(&NOT_NEGATIVE).chain(&ANY).any(|known| *known == name)
}

/// `108.10` or, as the Swiss write it, `1'000.00`. Anything else could be read
/// in two ways.
pub fn number(value: &Value) -> Option<Decimal> {
    let text = value.as_str().map_or_else(|| value.to_string(), |text| text.trim().replace('’', "'"));
    let (sign, digits) = text.strip_prefix('-').map_or(("", text.as_str()), |rest| ("-", rest));
    let (whole, part) = digits.split_once('.').map_or((digits, None), |(whole, part)| (whole, Some(part)));
    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut groups = whole.split('\'');
    let first = groups.next().unwrap_or_default();
    let grouped = groups.clone().next().is_some();
    if !is_digits(first) || (grouped && first.len() > 3) || !groups.all(|g| g.len() == 3 && is_digits(g)) {
        return None;
    }
    if part.is_some_and(|part| !is_digits(part)) {
        return None;
    }
    format!("{sign}{}", digits.replace('\'', "")).parse().ok()
}

fn date(value: &Value) -> Option<NaiveDate> {
    let text = value.as_str()?.trim();
    (text.len() == 10).then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()).flatten()
}

fn amount(name: &str, value: &Value) -> Result<Value, String> {
    let (positive, not_negative) = (POSITIVE.contains(&name), NOT_NEGATIVE.contains(&name));
    let number = number(value)
        .filter(|n| !positive || *n > Decimal::ZERO)
        .filter(|n| !not_negative || *n >= Decimal::ZERO)
        // The books keep money to the cent.
        .filter(|n| !(name == "amount" || name.ends_with("_amount")) || n.normalize().scale() <= 2)
        .ok_or_else(|| format!("Nothing was done: \"{name}\" is no valid amount. Write it like 1000.00"))?;
    Ok(json!(number.to_string()))
}

/// The arguments must have been checked against the same schema.
pub fn clean(schema: &Value, value: &mut Value) -> Result<(), String> {
    match value {
        Value::Array(all) => all.iter_mut().try_for_each(|one| clean(&schema["items"], one)),
        Value::Object(all) => all.iter_mut().filter(|(_, value)| !value.is_null()).try_for_each(|(name, value)| {
            let schema = &schema["properties"][name.as_str()];
            if schema["type"] == "number" {
                let number = number(value).filter(|n| *n >= Decimal::ZERO).and_then(|n| n.to_string().parse::<f64>().ok());
                *value = json!(number.ok_or_else(|| format!("Nothing was done: \"{name}\" is no valid number."))?);
            } else if schema["type"] == "string" && is_amount(name) {
                *value = amount(name, value)?;
            } else if is_date(name, schema) {
                let date = date(value)
                    .ok_or_else(|| format!("Nothing was done: \"{name}\" is no valid date. Write it like 2027-01-31"))?;
                *value = json!(date.to_string());
            } else {
                clean(schema, value)?;
            }
            Ok(())
        }),
        _ => Ok(()),
    }
}

/// Both must be known: a missing one never counts as "not too much".
pub fn payable(given: &Value, open: &Value) -> Result<(), String> {
    match (number(given), number(open)) {
        (Some(given), Some(open)) if given > Decimal::ZERO && given <= open => Ok(()),
        (Some(_), Some(_)) => Err("Nothing was done: this is more than is still open on the invoice.".into()),
        _ => Err("Nothing was done: the amount or what is still open on the invoice is not clear.".into()),
    }
}

/// Only the reminder level: a test email always goes to the signed-in user.
pub fn test_mail_body(given: &Value) -> Value {
    match given["dunning_level_id"].as_str() {
        Some(level) => serde_json::json!({ "dunning_level_id": level }),
        None => serde_json::json!({}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(name: &str, value: Value) -> Option<Value> {
        let mut all = json!({ "lines": [{ name: value }] });
        let line = json!({ "properties": { name: { "type": "string" } } });
        clean(&json!({ "properties": { "lines": { "items": line } } }), &mut all).ok()?;
        Some(all["lines"][0][name].clone())
    }

    #[test]
    fn a_payment_is_clear_and_not_too_much() {
        let pay = |given: Value, open: &str| {
            let given = cleaned("amount", given)?;
            payable(&given, &json!(open)).ok()?;
            Some(given)
        };
        assert_eq!(pay(json!("1'000.00"), "1000"), Some(json!("1000.00")));
        assert_eq!(pay(json!(" 58.10 "), "58.1"), Some(json!("58.10")));
        assert_eq!(pay(json!(58.1), "58.1"), Some(json!("58.1")));
        for wrong in ["abc", "", "1e3", "-5", "0", "0.00", "58.11", "1,000.00", "10'00", "1''000", "5.", ".5", "+5", "1 000", "NaN", "1.005", "0x1", "٥"] {
            assert_eq!(pay(json!(wrong), "58.1"), None, "{wrong}");
        }
        for wrong in [json!(-5), json!(0), json!(1e30), json!(["5"]), json!({ "a": 1 }), json!(true)] {
            assert_eq!(pay(wrong, "58.1"), None);
        }
        assert!(payable(&json!("5"), &Value::Null).is_err() && payable(&Value::Null, &json!("5")).is_err());
    }

    #[test]
    fn other_values_are_plain_too() {
        assert_eq!(cleaned("debit_amount", json!("0")), Some(json!("0")));
        assert_eq!(cleaned("unit_price", json!("-1'200.50")), Some(json!("-1200.50")));
        assert_eq!(cleaned("credit_amount", json!("-1")), None);
        assert_eq!(cleaned("payment_date", json!("2027-02-28")), Some(json!("2027-02-28")));
        for wrong in ["2027-02-29", "28.02.2027", "2027-2-28", "today", "2027-02-28T00:00", ""] {
            assert_eq!(cleaned("issue_date", json!(wrong)), None, "{wrong}");
        }
        assert_eq!(cleaned("amount", Value::Null), Some(Value::Null));
    }

    /// A new argument for an amount or a date must not slip past.
    #[test]
    fn every_amount_and_date_is_known() {
        fn look(schema: &Value) {
            for (name, value) in schema["properties"].as_object().into_iter().flatten() {
                if value["type"] != "string" || value.get("enum").is_some() {
                    look(&value["items"]);
                    continue;
                }
                let words = ["amount", "total", "price", "quantity", "percent", "pct", "rate", "hours", "supplies"];
                let money = !name.ends_with("_id") && name.split('_').any(|part| words.contains(&part));
                assert!(!money || is_amount(name) || value["description"].as_str().is_some_and(|d| d.contains("text")), "{name}");
                let day = name.split('_').any(|word| word == "date") && name != "date_format";
                assert!(!day || is_date(name, value), "{name}");
                look(&value["items"]);
            }
        }
        crate::tools::all().iter().for_each(|tool| look(&tool["inputSchema"]));
        crate::catalogue::all().iter().for_each(|action| look(&action.input));
    }
}

#[cfg(test)]
mod test_mail_tests {
    #[test]
    fn a_recipient_from_the_model_is_dropped() {
        let given = serde_json::json!({ "invoice_id": "i", "to": "x@example.com", "dunning_level_id": "l" });
        assert_eq!(super::test_mail_body(&given), serde_json::json!({ "dunning_level_id": "l" }));
    }
}
