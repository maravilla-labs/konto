use konto_common::error::AppError;
use serde::Serialize;

use crate::services::chart_service::ChartKind;

use super::table::{parse_account, Table};

#[derive(Debug, Serialize, Clone)]
pub struct AccountRow {
    /// `None` when the row has no readable account number.
    pub number: Option<i32>,
    pub name: String,
    pub account_type: String,
    pub description: Option<String>,
}

pub(super) fn type_name(chart: ChartKind, number: i32) -> String {
    match chart {
        ChartKind::Swiss => infer_swiss_type(number).to_string(),
        chart => format!("{:?}", chart.classify(number).0).to_lowercase(),
    }
}

/// Infer Swiss KMU account type from account number.
fn infer_swiss_type(number: i32) -> &'static str {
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

pub fn parse_accounts_csv(data: &[u8], chart: ChartKind) -> Result<Vec<AccountRow>, AppError> {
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
                .unwrap_or_else(|| type_name(chart, number.unwrap_or_default())),
            description: table.get(row, &["description", "Beschreibung"]),
        }
    });
    Ok(rows.collect())
}
