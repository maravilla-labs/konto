use konto_common::error::AppError;
use serde::Serialize;

use super::table::Table;

#[derive(Debug, Serialize, Clone)]
pub struct ProjectRow {
    pub bexio_id: Option<i32>,
    pub number: Option<String>,
    pub name: String,
    pub contact_name: Option<String>,
    pub contact_person: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub status: Option<String>,
    pub description: Option<String>,
    pub project_type: Option<String>,
    pub budget_time: Option<String>,
    pub budget_amount: Option<String>,
}

pub fn parse_projects_xlsx(data: &[u8]) -> Result<Vec<ProjectRow>, AppError> {
    let table = Table::read(data)?;
    table.require(&["Projekt"])?;
    let rows = table.rows.iter().map(|row| {
        let get = |name: &str| table.get(row, &[name]);
        ProjectRow {
            bexio_id: get("ID").and_then(|s| s.parse().ok()),
            number: get("Nr"),
            name: get("Projekt").unwrap_or_default(),
            contact_name: get("Kontakt"),
            contact_person: get("Kontaktperson"),
            start_date: get("Start"),
            end_date: get("Ende"),
            status: get("Status"),
            description: get("Text"),
            project_type: get("Projekttyp"),
            budget_time: get("Budgetierte Zeit gemäss Konditionen"),
            budget_amount: get("Budgetierte Kosten gemäss Konditionen"),
        }
    });
    Ok(rows.collect())
}
