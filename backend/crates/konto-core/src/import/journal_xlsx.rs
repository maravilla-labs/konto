use konto_common::error::AppError;
use rust_decimal::Decimal;
use serde::Serialize;

use super::table::{parse_account, parse_amount, parse_date, Table};

/// One row of the bexio journal: a debit account, a credit account, an amount.
#[derive(Debug, Serialize, Clone)]
pub struct JournalRow {
    pub bexio_id: Option<i32>,
    pub date: String,
    pub reference: Option<String>,
    pub debit_account: Option<i32>,
    pub credit_account: Option<i32>,
    pub description: Option<String>,
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub exchange_rate: Option<String>,
    pub base_amount: Option<String>,
    pub base_currency: Option<String>,
    pub vat_code: Option<String>,
    #[serde(skip)]
    pub debit_name: String,
    #[serde(skip)]
    pub credit_name: String,
}

pub fn parse_journal_xlsx(data: &[u8]) -> Result<Vec<JournalRow>, AppError> {
    let table = Table::read(data)?;
    for column in ["Datum", "Soll", "Haben", "Betrag"] {
        table.require(&[column])?;
    }
    let rows = table.rows.iter().map(|row| {
        let get = |name: &str| table.get(row, &[name]);
        let account = |name: &str| get(name).and_then(|s| parse_account(&s)).unzip();
        let (debit_account, debit_name) = account("Soll");
        let (credit_account, credit_name) = account("Haben");
        JournalRow {
            bexio_id: get("Id").and_then(|s| s.parse().ok()),
            date: get("Datum").unwrap_or_default(),
            reference: get("Referenz"),
            debit_account,
            credit_account,
            description: get("Beschreibung"),
            amount: get("Betrag"),
            currency: get("Buchungswährung"),
            exchange_rate: get("Umrechnungsfaktor"),
            base_amount: get("Betrag in Basiswährung"),
            base_currency: get("Währung in Basiswährung"),
            vat_code: get("MWST"),
            debit_name: debit_name.unwrap_or_default(),
            credit_name: credit_name.unwrap_or_default(),
        }
    });
    Ok(rows.collect())
}

/// A journal row that can be booked: amounts in the ledger currency.
#[derive(Debug, Clone)]
pub struct Booking {
    pub bexio_id: Option<i32>,
    pub date: chrono::NaiveDate,
    pub reference: Option<String>,
    pub debit: (i32, String),
    pub credit: (i32, String),
    pub text: String,
    pub amount: Decimal,
    /// Currency code, amount in that currency, rate. `None` in the ledger currency.
    pub foreign: Option<(String, Decimal, Decimal)>,
    pub vat: Option<String>,
}

impl Booking {
    /// Name of the row in the import log.
    pub fn label(&self) -> String {
        match (self.bexio_id, &self.reference) {
            (Some(id), _) => format!("Id {id}"),
            (None, Some(r)) => format!("{r} ({})", self.date),
            (None, None) => self.date.to_string(),
        }
    }

    pub fn touches(&self, accounts: &[i32]) -> bool {
        accounts.contains(&self.debit.0) || accounts.contains(&self.credit.0)
    }

    pub fn from_row(row: JournalRow, ledger_currency: &str) -> Result<Self, String> {
        let date = parse_date(&row.date).ok_or_else(|| format!("invalid date '{}'", row.date))?;
        let decimal = |v: &Option<String>| v.as_deref().and_then(parse_amount);
        let entered = decimal(&row.amount).ok_or("invalid amount")?;
        let (Some(debit), Some(credit)) = (row.debit_account, row.credit_account) else {
            return Err("debit or credit account is missing".to_string());
        };
        if let Some(base) = row.base_currency.as_deref().filter(|b| *b != ledger_currency) {
            return Err(format!("base currency is {base}, the ledger is kept in {ledger_currency}"));
        }

        let currency = row.currency.filter(|c| c != ledger_currency);
        let base = decimal(&row.base_amount);
        let rate = decimal(&row.exchange_rate).filter(|r| !r.is_zero());
        let (mut amount, foreign) = match currency {
            None => (base.unwrap_or(entered), None),
            Some(code) => {
                let amount = base
                    .or_else(|| rate.map(|r| (entered * r).round_dp(2)))
                    .ok_or("foreign currency row without base amount or rate")?;
                let rate = rate
                    .or_else(|| amount.checked_div(entered))
                    .unwrap_or(Decimal::ONE)
                    .round_dp(6);
                (amount, Some((code, entered.abs(), rate)))
            }
        };

        // A negative amount is the same booking with the sides swapped.
        let (mut debit, mut credit) = ((debit, row.debit_name), (credit, row.credit_name));
        if amount < Decimal::ZERO {
            std::mem::swap(&mut debit, &mut credit);
            amount = -amount;
        }
        Ok(Self {
            bexio_id: row.bexio_id,
            date,
            text: row
                .description
                .or_else(|| row.reference.clone())
                .unwrap_or_else(|| "Imported entry".to_string()),
            reference: row.reference,
            debit,
            credit,
            amount,
            foreign,
            vat: row.vat_code,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Debit,
    Credit,
}

/// The side that carries the VAT code: revenue, expense or asset, never the
/// VAT account itself or the bank/receivable/payable side. bexio prints the code
/// on the net row and on the tax row; tagging both would double the VAT.
pub fn vat_side(debit: i32, credit: i32) -> Option<Side> {
    let is_vat = |n: i32| (1170..1180).contains(&n) || (2200..2210).contains(&n);
    if is_vat(debit) || is_vat(credit) {
        return None;
    }
    let result = |n: i32| (3000..9000).contains(&n);
    let asset = |n: i32| (1200..2000).contains(&n);
    match (result(debit), result(credit)) {
        (true, false) => Some(Side::Debit),
        (false, true) => Some(Side::Credit),
        (true, true) => None,
        (false, false) => match (asset(debit), asset(credit)) {
            (true, false) => Some(Side::Debit),
            (false, true) => Some(Side::Credit),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vat_code_goes_to_the_net_side_only() {
        assert_eq!(vat_side(1100, 3400), Some(Side::Credit));
        assert_eq!(vat_side(3400, 1100), Some(Side::Debit)); // credit note
        assert_eq!(vat_side(4200, 2000), Some(Side::Debit));
        assert_eq!(vat_side(2000, 4900), Some(Side::Credit)); // supplier discount
        assert_eq!(vat_side(1521, 2000), Some(Side::Debit)); // investment
        assert_eq!(vat_side(1100, 2200), None);
        assert_eq!(vat_side(1170, 2000), None);
        assert_eq!(vat_side(1020, 1100), None);
    }
}
