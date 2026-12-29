//! Shared reading of CSV and Excel tables for the importers.

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use chrono::{Duration, NaiveDate};
use konto_common::error::AppError;
use rust_decimal::Decimal;
use std::io::Cursor;
use std::str::FromStr;

/// A table with a header row; all cells as trimmed text, empty cells as "".
pub struct Table {
    headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Reads an Excel workbook (first sheet) or a CSV separated by `;` or `,`.
    pub fn read(data: &[u8]) -> Result<Self, AppError> {
        let is_excel = data.starts_with(b"PK") || data.starts_with(&[0xD0, 0xCF]);
        let mut rows = if is_excel { read_xlsx(data)? } else { read_csv(data)? }.into_iter();
        let headers = rows
            .next()
            .ok_or_else(|| AppError::BadRequest("The file is empty".to_string()))?;
        let rows = rows.filter(|r| r.iter().any(|c| !c.is_empty())).collect();
        Ok(Self { headers, rows })
    }

    /// The cell under the first of `names` that is a column and not empty.
    pub fn get(&self, row: &[String], names: &[&str]) -> Option<String> {
        names
            .iter()
            .filter_map(|name| self.headers.iter().position(|h| h.eq_ignore_ascii_case(name)))
            .find_map(|i| row.get(i).filter(|c| !c.is_empty()).cloned())
    }

    pub fn require(&self, names: &[&str]) -> Result<(), AppError> {
        if names.iter().any(|n| self.headers.iter().any(|h| h.eq_ignore_ascii_case(n))) {
            return Ok(());
        }
        Err(AppError::BadRequest(format!("Column '{}' is missing", names[0])))
    }
}

fn read_xlsx(data: &[u8]) -> Result<Vec<Vec<String>>, AppError> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(data))
        .map_err(|e| AppError::BadRequest(format!("Cannot open XLSX: {e}")))?;
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| AppError::BadRequest("No sheets in workbook".to_string()))?
        .map_err(|e| AppError::BadRequest(format!("Cannot read sheet: {e}")))?;
    Ok(range.rows().map(|r| r.iter().map(cell_text).collect()).collect())
}

fn read_csv(data: &[u8]) -> Result<Vec<Vec<String>>, AppError> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let first = data.split(|b| *b == b'\n').next().unwrap_or_default();
    let count = |sep: u8| first.iter().filter(|b| **b == sep).count();
    let delimiter = if count(b';') > count(b',') { b';' } else { b',' };
    csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(data)
        .records()
        .map(|r| {
            r.map(|rec| rec.iter().map(clean).collect())
                .map_err(|e| AppError::BadRequest(format!("CSV parse error: {e}")))
        })
        .collect()
}

/// bexio puts an apostrophe in front of numbers so that Excel keeps them as text.
fn clean(s: &str) -> String {
    s.trim().trim_start_matches('\'').trim().to_string()
}

/// Excel turns texts such as "02/2021" into dates, so every cell type matters.
fn cell_text(cell: &Data) -> String {
    match cell {
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => clean(s),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) => excel_date(d.as_f64()).map(|d| d.to_string()).unwrap_or_default(),
        Data::Error(_) | Data::Empty => String::new(),
    }
}

/// Days since 1899-12-30; the time of day is of no use here.
fn excel_date(serial: f64) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_signed(Duration::try_days(serial as i64)?)
}

pub fn parse_date(s: &str) -> Option<NaiveDate> {
    ["%d.%m.%Y", "%Y-%m-%d"].iter().find_map(|f| NaiveDate::parse_from_str(s, f).ok())
}

/// Amounts as people write them in Switzerland: `1'234.50`, `1’234.50`, `1234.5`.
/// A decimal comma is refused rather than guessed.
pub fn parse_amount(s: &str) -> Option<Decimal> {
    let plain: String = s
        .chars()
        .filter(|c| !matches!(c, '\'' | '\u{2019}' | ' ' | '\u{a0}' | '\u{202f}'))
        .collect();
    Decimal::from_str(&plain).ok()
}

/// "1020 - Bank" or "1020" -> (1020, "Bank")
pub fn parse_account(s: &str) -> Option<(i32, String)> {
    let mut parts = s.splitn(2, char::is_whitespace);
    let number = parts.next()?.parse().ok()?;
    let name = parts.next().unwrap_or_default().trim().trim_start_matches('-').trim();
    Some((number, name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_separators_and_swiss_amounts() {
        for csv in ["Konto;Soll\n1020 - Bank;1'234.50\n;\n", "Konto,Soll\n1020 - Bank,1'234.50\n"] {
            let t = Table::read(csv.as_bytes()).unwrap();
            assert_eq!(t.rows.len(), 1);
            let account = t.get(&t.rows[0], &["konto"]).unwrap();
            assert_eq!(parse_account(&account), Some((1020, "Bank".to_string())));
            let amount = t.get(&t.rows[0], &["Debit", "Soll"]).unwrap();
            assert_eq!(parse_amount(&amount), Some(Decimal::new(123_450, 2)));
        }
        assert_eq!(parse_amount("12,50"), None);
        assert_eq!(parse_date("31.12.2026"), parse_date("2026-12-31"));
        assert_eq!(excel_date(44228.0), parse_date("2021-02-01"));
    }
}
