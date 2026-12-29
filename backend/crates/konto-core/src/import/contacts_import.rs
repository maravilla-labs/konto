use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::{contact, contact_relationship};
use sea_orm::*;
use std::collections::HashMap;

use super::contacts_csv::{parse_contacts_csv, ContactPersonRow, ContactRow};
use super::outcome::ImportOutcome;
use super::table::parse_date;
use crate::services::contact_relationship_service::ContactRelationshipService;
use crate::services::contact_service::ContactService;

const ALREADY: &str = "already in the contacts";

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Finds contacts by the names other bexio exports use for them.
pub struct ContactIndex {
    by_name: HashMap<String, Vec<String>>,
    by_number: HashMap<String, Vec<String>>,
}

impl ContactIndex {
    pub async fn load(db: &DatabaseConnection) -> Result<Self, AppError> {
        let (mut by_name, mut by_number) = (HashMap::new(), HashMap::new());
        let add = |map: &mut HashMap<String, Vec<String>>, key: String, id: &str| {
            let ids = map.entry(key).or_default();
            if !ids.iter().any(|i| i == id) {
                ids.push(id.to_string());
            }
        };
        for c in contact::Entity::find().all(db).await.map_err(db_err)? {
            let second = c.name2.clone().unwrap_or_default();
            for name in [
                c.name1.clone(),
                format!("{} {second}", c.name1),
                format!("{second} {}", c.name1),
            ] {
                add(&mut by_name, name.trim().to_string(), &c.id);
            }
            if let Some(n) = c.customer_number {
                add(&mut by_number, n, &c.id);
            }
        }
        Ok(Self { by_name, by_number })
    }

    /// The contact, or why it cannot be told which one is meant.
    pub fn find(&self, number: Option<&str>, name: Option<&str>) -> Result<Option<String>, String> {
        if let Some([id]) = number.and_then(|n| self.by_number.get(n)).map(Vec::as_slice) {
            return Ok(Some(id.clone()));
        }
        let Some(name) = name.or(number) else { return Ok(None) };
        match self.by_name.get(name).map(Vec::as_slice) {
            Some([id]) => Ok(Some(id.clone())),
            Some(_) => Err(format!("contact '{name}' exists more than once")),
            None => Err(format!("contact '{name}' not found")),
        }
    }
}

/// Creates contacts, then the contact persons of companies with their relationship.
pub async fn execute_contacts_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let rows = parse_contacts_csv(data)?;
    let mut out = ImportOutcome::new(rows.len());
    let existing = contact::Entity::find().all(db).await.map_err(db_err)?;
    let mut by_id: HashMap<i32, String> =
        existing.iter().filter_map(|c| c.bexio_id.map(|b| (b, c.id.clone()))).collect();
    let mut without_id: Vec<&contact::Model> =
        existing.iter().filter(|c| c.bexio_id.is_none()).collect();
    let mut pending = Vec::new();

    for row in &rows {
        let label = format!("{} {}", row.name1, row.name2.as_deref().unwrap_or_default());
        let label = label.trim();
        if row.name1.is_empty() {
            out.error(format!("Contact {}: no name", row.bexio_id.unwrap_or_default()));
            continue;
        }
        let same = |c: &&contact::Model| {
            c.name1 == row.name1 && c.name2 == row.name2 && c.contact_type == row.contact_type
        };
        let id = if let Some(id) = row.bexio_id.and_then(|b| by_id.get(&b)) {
            out.skip(ALREADY, label);
            id.clone()
        } else if let Some(i) = without_id.iter().position(same) {
            // Imported before the bexio Id was kept, or entered by hand.
            let known = without_id.remove(i);
            let mut model: contact::ActiveModel = known.clone().into();
            model.bexio_id = Set(row.bexio_id);
            model.update(db).await.map_err(db_err)?;
            out.skip(ALREADY, label);
            known.id.clone()
        } else {
            match create_contact(db, row).await {
                Ok(id) => {
                    out.imported += 1;
                    if let Some(b) = row.bexio_id {
                        by_id.insert(b, id.clone());
                    }
                    id
                }
                Err(e) => {
                    out.error(format!("Contact '{label}': {e}"));
                    continue;
                }
            }
        };
        for (i, person) in row.contact_persons.iter().enumerate() {
            pending.push((id.clone(), person, i == 0));
        }
    }

    // A person may also be a contact of its own further down in the file.
    let mut persons = 0;
    for (company_id, person, is_primary) in pending {
        match add_person(db, &company_id, person, is_primary).await {
            Ok(added) => persons += i32::from(added),
            Err(e) => out.note(format!("Contact person '{}': {e}", person.full_name())),
        }
    }
    if persons > 0 {
        out.note(format!("{persons} contact persons added to their companies"));
    }
    Ok(out)
}

async fn create_contact(db: &DatabaseConnection, row: &ContactRow) -> Result<String, AppError> {
    let row = row.clone();
    let category = if row.contact_type == "company" { "company" } else { "person" };
    let contact = ContactService::create(
        db,
        &row.contact_type,
        &row.name1,
        row.name2,
        row.email,
        row.phone,
        row.address,
        row.postal_code,
        row.city,
        row.country,
        row.language,
        row.notes,
        row.salutation,
        row.title,
        row.email2,
        row.phone2,
        row.mobile,
        row.fax,
        row.industry,
        iso_date(row.birthday),
        row.employee_count,
        row.trade_register_number,
        row.salutation_form,
        row.website,
        row.vat_number,
        Some(category.to_string()),
        row.number,
        None, // vat_mode
    )
    .await?;
    let id = contact.id.clone();
    let mut model: contact::ActiveModel = contact.into();
    model.bexio_id = Set(row.bexio_id);
    model.updated_at = Set(Utc::now().naive_utc());
    model.update(db).await.map_err(db_err)?;
    Ok(id)
}

fn iso_date(date: Option<String>) -> Option<String> {
    date.as_deref().and_then(parse_date).map(|d| d.to_string())
}

/// Adds a contact person to a company unless the company already has it.
/// name1 = last name, name2 = first name, as bexio does for private contacts.
async fn add_person(
    db: &DatabaseConnection,
    company_id: &str,
    kp: &ContactPersonRow,
    is_primary: bool,
) -> Result<bool, AppError> {
    let (name1, name2) = match (&kp.nachname, &kp.vorname) {
        (Some(last), first) => (last.clone(), first.clone()),
        (None, first) => (first.clone().unwrap_or_default(), None),
    };
    let linked: Vec<String> = contact_relationship::Entity::find()
        .filter(contact_relationship::Column::OrgContactId.eq(company_id))
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .map(|r| r.person_contact_id)
        .collect();
    let same_name = contact::Entity::find()
        .filter(contact::Column::ContactType.eq("person"))
        .filter(contact::Column::Name1.eq(&name1))
        .all(db)
        .await
        .map_err(db_err)?;
    let same_name: Vec<_> = same_name.into_iter().filter(|p| p.name2 == name2).collect();
    if same_name.iter().any(|p| linked.contains(&p.id)) {
        return Ok(false);
    }

    let person_id = match same_name.as_slice() {
        [person] => person.id.clone(),
        _ => create_person(db, &name1, name2, kp.clone()).await?,
    };
    ContactRelationshipService::create(
        db,
        &person_id,
        company_id,
        Some("Kontaktperson".to_string()),
        None, // position
        None, // department
        is_primary,
        None, // notes
    )
    .await?;
    Ok(true)
}

async fn create_person(
    db: &DatabaseConnection,
    name1: &str,
    name2: Option<String>,
    kp: ContactPersonRow,
) -> Result<String, AppError> {
    let person = ContactService::create(
        db,
        "person",
        name1,
        name2,
        kp.email,
        kp.phone,
        kp.address,
        kp.postal_code,
        kp.city,
        kp.country,
        kp.language,
        kp.notes,
        kp.anrede,
        kp.titel,
        kp.email2,
        kp.phone2,
        kp.mobile,
        kp.fax,
        None, // industry
        iso_date(kp.birthday),
        None, // employee_count
        None, // trade_register_number
        kp.anredeform,
        kp.website,
        None, // vat_number
        Some("person".to_string()),
        None, // customer_number
        None, // vat_mode
    )
    .await?;
    Ok(person.id)
}
