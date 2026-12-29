use konto_common::enums::ProjectStatus;
use konto_common::error::AppError;
use konto_db::entities::project;
use rust_decimal::Decimal;
use sea_orm::*;

use super::contacts_import::ContactIndex;
use super::outcome::ImportOutcome;
use super::projects_xlsx::parse_projects_xlsx;
use super::table::{parse_amount, parse_date};
use super::time_entries_csv::parse_duration_minutes;
use crate::services::project_service::ProjectService;

const ALREADY: &str = "already in the projects";

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn status_of(bexio: Option<&str>) -> Option<ProjectStatus> {
    match bexio.unwrap_or_default().to_lowercase().as_str() {
        "aktiv" | "offen" | "active" | "open" => Some(ProjectStatus::Active),
        "archiviert" | "archived" => Some(ProjectStatus::Archived),
        "abgeschlossen" | "completed" => Some(ProjectStatus::Completed),
        "pausiert" | "on hold" => Some(ProjectStatus::OnHold),
        _ => None,
    }
}

pub async fn execute_projects_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let rows = parse_projects_xlsx(data)?;
    let mut out = ImportOutcome::new(rows.len());
    let contacts = ContactIndex::load(db).await?;
    let mut existing = project::Entity::find().all(db).await.map_err(db_err)?;

    for row in rows {
        let label = format!("{} {}", row.number.as_deref().unwrap_or_default(), row.name);
        let label = label.trim();
        if row.name.is_empty() {
            out.error(format!("Project {label}: no name"));
            continue;
        }
        if existing.iter().any(|p| p.bexio_id.is_some() && p.bexio_id == row.bexio_id) {
            out.skip(ALREADY, label);
            continue;
        }
        // Imported before the bexio Id was kept, or entered by hand.
        let same = |p: &project::Model| {
            p.bexio_id.is_none() && p.name == row.name && p.number == row.number
        };
        if let Some(i) = existing.iter().position(same) {
            let mut model: project::ActiveModel = existing.remove(i).into();
            model.bexio_id = Set(row.bexio_id);
            existing.push(model.update(db).await.map_err(db_err)?);
            out.skip(ALREADY, label);
            continue;
        }

        let contact_id = contacts.find(None, row.contact_name.as_deref()).unwrap_or_else(|e| {
            out.note(format!("Project {label}: {e}, imported without contact"));
            None
        });
        let status = status_of(row.status.as_deref()).unwrap_or_else(|| {
            let status = row.status.as_deref().unwrap_or("empty");
            out.note(format!("Project {label}: status '{status}' is unknown, set to active"));
            ProjectStatus::Active
        });
        let budget_hours = row
            .budget_time
            .as_deref()
            .and_then(parse_duration_minutes)
            .map(|m| (Decimal::from(m) / Decimal::from(60)).round_dp(2));
        let budget_amount = row.budget_amount.as_deref().and_then(parse_amount);

        let created = ProjectService::create(
            db,
            &row.name,
            row.number,
            contact_id,
            None, // language
            row.start_date.as_deref().and_then(parse_date),
            row.end_date.as_deref().and_then(parse_date),
            row.description,
            budget_hours,
            budget_amount.filter(|a| !a.is_zero()),
            None, // hourly_rate
            None, // soft_budget_hours
            None, // hard_budget_hours
            None, // soft_budget_amount
            None, // hard_budget_amount
            None, // contact_person_id
            None, // invoicing_method
            None, // currency
            None, // rounding_method
            None, // rounding_factor_minutes
            None, // flat_rate_total
            None, // owner_id
        )
        .await;
        match created {
            Ok(p) => {
                let mut model: project::ActiveModel = p.into();
                model.bexio_id = Set(row.bexio_id);
                model.status = Set(status.to_string());
                model.project_type = Set(row.project_type);
                model.contact_person_name = Set(row.contact_person);
                existing.push(model.update(db).await.map_err(db_err)?);
                out.imported += 1;
            }
            Err(e) => out.error(format!("Project {label}: {e}")),
        }
    }
    Ok(out)
}
