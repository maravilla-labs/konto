use konto_common::error::AppError;
use konto_db::entities::{employee, expense};
use konto_db::repository::contact_repo::ContactRepo;
use sea_orm::{ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter};

use super::country;
use super::iban::normalize_iban;
use super::pain_001_payment::Party;

pub struct Payee {
    pub party: Party,
    pub iban: Option<String>,
    pub bic: Option<String>,
}

/// The IBAN to pay: the one on the bill, else the payee's.
pub fn iban_to_pay(e: &expense::Model, payee: Option<&Payee>) -> Option<String> {
    e.payee_iban
        .as_deref()
        .or_else(|| payee.and_then(|p| p.iban.as_deref()))
        .map(normalize_iban)
        .filter(|i| !i.is_empty())
}

/// Whether a person still has to confirm where the money of a received
/// e-invoice goes. The IBAN confirmed has to be the one that would be paid.
pub fn iban_unconfirmed(e: &expense::Model, pay_to: Option<&str>) -> bool {
    e.supplier_invoice_number.is_some() && pay_to.is_some_and(|iban| e.confirmed_iban.as_deref() != Some(iban))
}

/// Why, as keys the screens translate.
pub async fn iban_doubt(db: &DatabaseConnection, e: &expense::Model) -> Result<Option<String>, AppError> {
    let pay_to = iban_to_pay(e, find_payee(db, e).await?.as_ref());
    Ok(iban_unconfirmed(e, pay_to.as_deref()).then(|| e.iban_check.clone().unwrap_or_else(|| "iban_changed".into())))
}

/// The supplier of a bill, or the employee who handed in a report.
pub async fn find_payee(db: &impl ConnectionTrait, e: &expense::Model) -> Result<Option<Payee>, AppError> {
    if e.expense_type == "report" {
        let Some(id) = &e.employee_id else { return Ok(None) };
        // `employee_id` holds a user, who is linked to the employee record.
        let found = employee::Entity::find()
            .filter(
                Condition::any()
                    .add(employee::Column::UserId.eq(id))
                    .add(employee::Column::Id.eq(id)),
            )
            .one(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        return Ok(found.map(|p| Payee {
            party: Party {
                name: format!("{} {}", p.first_name, p.last_name),
                street: p.street,
                postal_code: p.postal_code,
                city: p.city,
                country: country::code(&p.country),
            },
            iban: Some(p.iban),
            bic: p.bic,
        }));
    }
    let Some(id) = &e.contact_id else { return Ok(None) };
    let found = ContactRepo::find_by_id(db, id).await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(found.map(|c| Payee {
        party: Party {
            name: format!("{} {}", c.name1, c.name2.unwrap_or_default()).trim().to_string(),
            street: c.address.unwrap_or_default(),
            postal_code: c.postal_code.unwrap_or_default(),
            city: c.city.unwrap_or_default(),
            country: country::code(&c.country.unwrap_or_default()),
        },
        iban: c.iban,
        bic: None,
    }))
}
