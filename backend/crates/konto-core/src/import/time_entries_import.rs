use chrono::{NaiveDate, Utc};
use konto_common::enums::TimeEntryStatus;
use konto_common::error::AppError;
use konto_db::entities::{activity_type, project, time_entry};
use sea_orm::*;
use std::collections::HashMap;
use uuid::Uuid;

use super::contacts_import::ContactIndex;
use super::outcome::ImportOutcome;
use super::table::{parse_amount, parse_date};
use super::time_entries_csv::parse_time_entries_csv;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// The time export has no Id, so an entry is recognised by its content. Two
/// identical entries on one day are possible, hence the counting.
type Content = (NaiveDate, i32, Option<String>);

pub async fn execute_time_entries_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let rows = parse_time_entries_csv(data)?;
    let mut out = ImportOutcome::new(rows.len());
    let contacts = ContactIndex::load(db).await?;
    let projects = project::Entity::find().all(db).await.map_err(db_err)?;
    let mut activities: HashMap<String, String> = activity_type::Entity::find()
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .map(|a| (a.name, a.id))
        .collect();
    let mut existing: HashMap<Content, Vec<time_entry::Model>> = HashMap::new();
    for e in time_entry::Entity::find().all(db).await.map_err(db_err)? {
        let content = (e.date, e.actual_minutes, e.description.clone());
        existing.entry(content).or_default().push(e);
    }

    for (i, row) in rows.into_iter().enumerate() {
        let label = format!("Row {} ({})", i + 2, row.date);
        let Some(date) = parse_date(&row.date) else {
            out.error(format!("{label}: invalid date"));
            continue;
        };
        let Some(minutes) = row.actual_minutes else {
            out.error(format!("{label}: the time spent is not readable"));
            continue;
        };
        let contact_id = contacts
            .find(row.contact_number.as_deref(), row.contact_name.as_deref())
            .unwrap_or_else(|e| {
                out.note(format!("{label}: {e}, imported without contact"));
                None
            });
        let project_id = row.project_name.as_deref().and_then(|name| {
            let found = pick_project(&projects, name, contact_id.as_deref(), date);
            if found.is_none() {
                out.note(format!("{label}: project '{name}' not found, imported without project"));
            }
            found
        });

        let same = existing.get_mut(&(date, minutes, row.description.clone())).and_then(|list| {
            let linked = list.iter().position(|e| e.project_id == project_id);
            linked.or_else(|| list.iter().position(|e| e.project_id.is_none())).map(|i| list.remove(i))
        });
        if let Some(entry) = same {
            // Earlier imports did not link entries to their project and contact.
            if entry.project_id.is_none() && project_id.is_some() {
                let mut entry: time_entry::ActiveModel = entry.into();
                entry.project_id = Set(project_id);
                entry.contact_id = Set(contact_id);
                entry.update(db).await.map_err(db_err)?;
            }
            out.skip("already in the time entries", label);
            continue;
        }

        let activity_type_id = match row.activity {
            Some(name) => Some(ensure_activity(db, &mut activities, name, &mut out).await?),
            None => None,
        };
        let raw_status = row.status.unwrap_or_default().to_lowercase();
        let status = match raw_status.as_str() {
            "erledigt" | "done" => TimeEntryStatus::Done,
            "fakturiert" | "invoiced" => TimeEntryStatus::Invoiced,
            "in arbeit" | "in_progress" => TimeEntryStatus::InProgress,
            "" | "offen" | "pending" | "active" => TimeEntryStatus::Pending,
            other => {
                out.note(format!("{label}: status '{other}' is unknown, set to pending"));
                TimeEntryStatus::Pending
            }
        };
        let decimal = |v: Option<String>| v.as_deref().and_then(parse_amount);
        let now = Utc::now().naive_utc();
        let model = time_entry::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(project_id),
            contact_id: Set(contact_id),
            user_id: Set(None),
            activity_type_id: Set(activity_type_id),
            date: Set(date),
            estimated_minutes: Set(row.estimated_minutes),
            actual_minutes: Set(minutes),
            flat_amount: Set(decimal(row.flat_amount)),
            description: Set(row.description),
            travel_minutes: Set(row.travel_minutes),
            travel_flat_rate: Set(decimal(row.travel_flat_rate)),
            travel_distance: Set(decimal(row.travel_distance).filter(|d| !d.is_zero())),
            quantity: Set(None),
            status: Set(status.to_string()),
            billed: Set(status == TimeEntryStatus::Invoiced),
            billable: Set(true),
            start_time: Set(None),
            end_time: Set(None),
            bexio_id: Set(None),
            task_id: Set(None),
            timesheet_id: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        };
        match model.insert(db).await {
            Ok(_) => out.imported += 1,
            Err(e) => out.error(format!("{label}: {e}")),
        }
    }
    Ok(out)
}

/// Project names repeat. Prefer the customer's project that was running on
/// the day, and of those the one that started last.
fn pick_project(
    projects: &[project::Model],
    name: &str,
    contact_id: Option<&str>,
    date: NaiveDate,
) -> Option<String> {
    projects
        .iter()
        .filter(|p| p.name == name)
        .max_by_key(|p| {
            let running = p.start_date.is_none_or(|s| s <= date) && p.end_date.is_none_or(|e| e >= date);
            (p.contact_id.as_deref() == contact_id, running, p.start_date)
        })
        .map(|p| p.id.clone())
}

async fn ensure_activity(
    db: &DatabaseConnection,
    known: &mut HashMap<String, String>,
    name: String,
    out: &mut ImportOutcome,
) -> Result<String, AppError> {
    if let Some(id) = known.get(&name) {
        return Ok(id.clone());
    }
    let id = Uuid::new_v4().to_string();
    let model = activity_type::ActiveModel {
        id: Set(id.clone()),
        name: Set(name.clone()),
        is_active: Set(true),
        unit_type: Set("hour".to_string()),
        default_rate: Set(None),
    };
    model.insert(db).await.map_err(db_err)?;
    out.note(format!("Activity '{name}' was missing and has been added"));
    known.insert(name, id.clone());
    Ok(id)
}
