use konto_common::error::AppError;
use serde::Serialize;

use super::table::Table;

#[derive(Debug, Serialize, Clone)]
pub struct TimeEntryRow {
    pub contact_number: Option<String>,
    pub contact_name: Option<String>,
    pub project_name: Option<String>,
    pub date: String,
    pub estimated_minutes: Option<i32>,
    /// `None` when not readable as hours:minutes.
    pub actual_minutes: Option<i32>,
    pub flat_amount: Option<String>,
    pub activity: Option<String>,
    pub description: Option<String>,
    pub travel_minutes: Option<i32>,
    pub travel_flat_rate: Option<String>,
    pub travel_distance: Option<String>,
    pub status: Option<String>,
}

/// "7:30", also with more than 24 hours.
pub(super) fn parse_duration_minutes(s: &str) -> Option<i32> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed == "00:00" {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() == 2 {
        let hours: i32 = parts[0].trim().parse().ok()?;
        let mins: i32 = parts[1].trim().parse().ok()?;
        Some(hours * 60 + mins)
    } else {
        None
    }
}

pub fn parse_time_entries_csv(data: &[u8]) -> Result<Vec<TimeEntryRow>, AppError> {
    let table = Table::read(data)?;
    table.require(&["Datum"])?;
    table.require(&["Effektiver Aufwand"])?;
    let mut rows = Vec::new();

    for row in &table.rows {
        let get = |name: &str| table.get(row, &[name]);

        // No time at all is fine for flat amounts, unreadable text is not.
        let actual = match get("Effektiver Aufwand").as_deref() {
            None | Some("00:00") => Some(0),
            Some(time) => parse_duration_minutes(time),
        };

        rows.push(TimeEntryRow {
            contact_number: get("Nr."),
            contact_name: get("Name 1"),
            project_name: get("Projekt"),
            date: get("Datum").unwrap_or_default(),
            estimated_minutes: get("Geschätzter Aufwand").and_then(|s| parse_duration_minutes(&s)),
            actual_minutes: actual,
            flat_amount: get("Pauschal-Betrag"),
            activity: get("Tätigkeit"),
            description: get("Text"),
            travel_minutes: get("Reisezeit").and_then(|s| parse_duration_minutes(&s)),
            travel_flat_rate: get("Reisepauschale"),
            travel_distance: get("Reisedistanz"),
            status: get("Status"),
        });
    }

    Ok(rows)
}
