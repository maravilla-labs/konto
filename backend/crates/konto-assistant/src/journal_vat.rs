//! A VAT rate on a journal line makes the VAT return take that line's amount as
//! the amount without VAT. Nothing books the VAT by itself, so it has to be there.

use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value;

use crate::api::Books;
use crate::run::text;
use crate::values::number;

/// Accounts of input VAT and of VAT owed.
const INPUT: std::ops::Range<u64> = 1170..1180;
const OWED: std::ops::Range<u64> = 2200..2210;

fn cents(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// Rounded line by line, as expenses and invoices book it, or once per rate.
#[derive(Default)]
struct Due {
    by_line: Decimal,
    exact: std::collections::HashMap<String, Decimal>,
}

impl Due {
    fn add(&mut self, rate: &str, tax: Decimal) {
        self.by_line += cents(tax);
        *self.exact.entry(rate.into()).or_default() += tax;
    }

    fn fits(&self, booked: Decimal) -> bool {
        booked == self.by_line || booked == self.exact.values().map(|tax| cents(*tax)).sum()
    }
}

impl Books {
    pub async fn check_journal_vat(&self, given: &Value) -> Result<(), String> {
        let lines = given["lines"].as_array().cloned().unwrap_or_default();
        if lines.iter().all(|line| line["vat_rate_id"].is_null()) {
            return Ok(());
        }
        let rates = self.rows("/vat-rates", &[]).await?;
        let accounts = self.rows("/accounts", &[]).await?;
        let (mut input, mut owed) = (Due::default(), Due::default());
        let (mut booked_input, mut booked_owed) = (Decimal::ZERO, Decimal::ZERO);
        for line in &lines {
            let account = accounts.iter().find(|a| a["id"] == line["account_id"])
                .ok_or("Nothing was done: there is no such account. See find_accounts.")?;
            let account_number = account["number"].as_u64().unwrap_or_default();
            let debit = number(&line["debit_amount"]).unwrap_or_default() - number(&line["credit_amount"]).unwrap_or_default();
            let on_vat = INPUT.contains(&account_number) || OWED.contains(&account_number);
            if INPUT.contains(&account_number) {
                booked_input += debit;
            } else if OWED.contains(&account_number) {
                booked_owed += debit;
            }
            if line["vat_rate_id"].is_null() {
                continue;
            }
            if on_vat {
                return Err(format!("Nothing was done: the line on VAT account {account_number} must not have a vat_rate_id. \
                    The rate belongs on the line with the amount without VAT."));
            }
            let rate = rates.iter().find(|r| r["id"] == line["vat_rate_id"])
                .ok_or("Nothing was done: there is no such VAT rate. See booking_options.")?;
            let tax = debit * number(&rate["rate"]).unwrap_or_default() / Decimal::ONE_HUNDRED;
            let id = text(&rate["id"]);
            // As the VAT return tells purchases from sales.
            let acquisition = rate["vat_category"] == "acquisition";
            let purchase = acquisition || rate["vat_type"] == "input"
                || matches!(account["account_type"].as_str(), Some("asset" | "expense"));
            if acquisition {
                owed.add(&id, -tax);
                // With the net tax rate method the tax is a cost, not input VAT.
                if self.get("/settings", &[]).await?["vat_method"] != "flat_rate" {
                    input.add(&id, tax);
                }
            } else if purchase {
                input.add(&id, tax);
            } else {
                owed.add(&id, tax);
            }
        }
        if input.fits(booked_input) && owed.fits(booked_owed) {
            return Ok(());
        }
        let needed: Vec<String> = [(input.by_line, "input VAT", INPUT.start), (owed.by_line, "VAT owed", OWED.start)]
            .into_iter()
            .filter(|(tax, ..)| !tax.is_zero())
            .map(|(tax, what, account)| {
                let side = if tax > Decimal::ZERO { "debit" } else { "credit" };
                format!("{what} {:.2} as {side} on account {account}", tax.abs())
            })
            .collect();
        Err(format!(
            "Nothing was done: the VAT on the lines with a vat_rate_id is missing or does not fit. A line with a rate \
             carries the amount without VAT, and the VAT has its own line without vat_rate_id. Needed: {}. \
             For a purchase use create_expense_draft, which does this from the receipt total.",
            if needed.is_empty() { "no amount on the VAT accounts".into() } else { needed.join(" and ") }
        ))
    }
}
