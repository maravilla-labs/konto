use konto_common::error::AppError;
use serde::Serialize;

use super::table::{parse_account, Table};

#[derive(Debug, Serialize, Clone)]
pub struct AccountRow {
    /// `None` when the row has no readable account number.
    pub number: Option<i32>,
    pub name: String,
    pub account_type: String,
    pub description: Option<String>,
}

/// Infer Swiss KMU account type from account number.
pub(super) fn infer_account_type(number: i32) -> &'static str {
    match number {
        1..=1999 => "asset",
        2000..=2799 => "liability",
        2800..=2999 => "equity",
        3000..=3999 => "revenue",
        9000.. => "system",
        _ => "expense",
    }
}

const NUMBER: [&str; 5] = ["number", "Konto", "Nr", "Nr.", "Account"];

pub fn parse_accounts_csv(data: &[u8]) -> Result<Vec<AccountRow>, AppError> {
    let table = Table::read(data)?;
    table.require(&NUMBER)?;
    let rows = table.rows.iter().map(|row| {
        let raw = table.get(row, &NUMBER);
        // Handles "1020 - Bank UBS" as well as "1020"
        let (number, label) = raw.as_deref().and_then(parse_account).unzip();
        let name = table
            .get(row, &["name", "Bezeichnung", "Description"])
            .or(label.filter(|l| !l.is_empty()))
            .or_else(|| number.map(|n| format!("Account {n}")))
            .or(raw)
            .unwrap_or_default();
        AccountRow {
            number,
            name,
            account_type: table
                .get(row, &["type", "Typ", "account_type"])
                .unwrap_or_else(|| infer_account_type(number.unwrap_or_default()).to_string()),
            description: table.get(row, &["description", "Beschreibung"]),
        }
    });
    Ok(rows.collect())
}
