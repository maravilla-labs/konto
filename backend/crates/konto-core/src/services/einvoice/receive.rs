//! Turns a received e-invoice into a pending expense and keeps the file.

use konto_common::error::AppError;
use konto_db::entities::{contact, currency, expense, expense_vat};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;
use uuid::Uuid;

use super::{read, EInvoice, Party, Tax};
use crate::services::chart_service::ChartKind;
use crate::services::contact_service::ContactService;
use crate::services::expense_payee::{find_payee, iban_to_pay, iban_unconfirmed};
use crate::services::expense_receipt_service::ExpenseReceiptService;
use crate::services::expense_service::ExpenseService;
use crate::services::iban::normalize_iban;
use crate::services::settings_service::SettingsService;
use crate::services::storage::StorageService;

#[derive(Debug, Serialize)]
pub struct Received {
    pub expense_id: String,
    /// Keys the screens translate: what somebody should look at
    pub warnings: Vec<&'static str>,
    pub invoice: EInvoice,
}

const EU: [&str; 26] = [
    "AT", "BE", "BG", "CY", "CZ", "DK", "EE", "ES", "FI", "FR", "GR", "HR", "HU", "IE", "IT", "LT", "LU", "LV",
    "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK",
];

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// The VAT code of a part of the bill, the net to book and the tax on it.
fn part(tax: &Tax, seller_country: &str, german: bool, warnings: &mut Vec<&'static str>) -> (Option<&'static str>, Decimal, Decimal) {
    let seven = tax.rate == Decimal::from(7);
    let rate = match tax.category.as_str() {
        "S" if tax.rate == Decimal::from(19) => Some("vat-de-v19"),
        "S" if seven => Some("vat-de-v7"),
        // The buyer owes the tax.
        "AE" if EU.contains(&seller_country) => Some("vat-de-eub19"),
        "AE" => Some("vat-de-b19"),
        "K" => Some("vat-de-eu19"),
        _ => None,
    };
    match rate.filter(|_| german) {
        Some(id) => (Some(id), tax.basis, tax.amount),
        None => {
            // Tax that cannot be deducted here is part of the cost.
            if !tax.amount.is_zero() {
                warnings.push("tax_not_deductible");
            }
            (None, tax.basis + tax.amount, Decimal::ZERO)
        }
    }
}

fn plain(value: &str) -> String {
    value.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

/// The VAT ID decides; a name alone is only a guess, and never one against two
/// different VAT IDs.
fn known_supplier<'a>(
    seller: &Party,
    contacts: &'a [contact::Model],
    warnings: &mut Vec<&'static str>,
) -> Option<&'a contact::Model> {
    let vat = seller.vat_id.as_deref().map(plain).filter(|v| !v.is_empty());
    let vat_of = |c: &contact::Model| c.vat_number.as_deref().map(plain).filter(|v| !v.is_empty());
    if let Some(found) = vat.as_ref().and_then(|id| contacts.iter().find(|c| vat_of(c).as_ref() == Some(id))) {
        return Some(found);
    }
    let named: Vec<_> = contacts.iter().filter(|c| plain(&c.name1) == plain(&seller.name)).collect();
    if let Some(found) = named.iter().find(|c| vat.is_none() || vat_of(c).is_none()) {
        warnings.push("supplier_by_name");
        return Some(found);
    }
    if !named.is_empty() {
        warnings.push("vat_id_differs");
    }
    None
}

/// The supplier among the contacts, or a new one.
async fn supplier(
    db: &DatabaseConnection,
    invoice: &EInvoice,
    warnings: &mut Vec<&'static str>,
) -> Result<contact::Model, AppError> {
    let seller = &invoice.seller;
    let contacts = contact::Entity::find().all(db).await.map_err(database)?;
    if let Some(found) = known_supplier(seller, &contacts, warnings) {
        return Ok(found.clone());
    }
    ContactService::create(
        db, "company", &seller.name, None, None, None, seller.street.clone(), seller.postal_code.clone(),
        seller.city.clone(), seller.country.clone(), None, None, None, None, None, None, None, None, None, None,
        None, None, None, None, seller.vat_id.clone(), None, None, None,
    )
    .await
}

/// Whether a person has already vouched for this IBAN of the supplier: by
/// storing it on the contact, or by confirming it on an earlier bill.
async fn trusted_by(
    db: &DatabaseConnection,
    iban: &str,
    contact: &contact::Model,
    warnings: &mut Vec<&'static str>,
) -> Result<Option<&'static str>, AppError> {
    if let Some(stored) = contact.iban.as_deref().map(normalize_iban).filter(|i| !i.is_empty()) {
        if stored != iban {
            warnings.push("iban_differs");
            return Ok(None);
        }
        return Ok(Some("contact"));
    }
    let earlier = expense::Entity::find()
        .filter(expense::Column::ContactId.eq(contact.id.as_str()))
        .filter(expense::Column::ConfirmedIban.eq(iban))
        .one(db)
        .await
        .map_err(database)?;
    if earlier.is_none() {
        warnings.push("iban_unverified");
    }
    Ok(earlier.map(|_| "earlier"))
}

/// A person has compared the IBAN an e-invoice brought; payments may go there.
pub async fn confirm_iban(db: &DatabaseConnection, expense_id: &str, seen: &str, user_id: &str) -> Result<String, AppError> {
    let _settling = crate::services::settling_lock::lock_settling().await;
    let expense = ExpenseService::get_expense_model(db, expense_id).await?;
    let payee = find_payee(db, &expense).await?;
    let pay_to = iban_to_pay(&expense, payee.as_ref()).unwrap_or_default();
    if pay_to.is_empty() || !iban_unconfirmed(&expense, Some(&pay_to)) {
        return Err(AppError::Refused { code: "iban_none", message: "There is no IBAN to confirm".into() });
    }
    if pay_to != normalize_iban(seen) {
        return Err(AppError::Conflict("The IBAN to pay is not the one shown. Check it again".into()));
    }
    let mut model: expense::ActiveModel = expense.into();
    model.iban_check = Set(None);
    model.confirmed_iban = Set(Some(pay_to.clone()));
    model.iban_confirmed_by = Set(Some(user_id.to_string()));
    model.update(db).await.map_err(database)?;
    Ok(pay_to)
}

pub async fn receive(
    db: &DatabaseConnection,
    storage: &dyn StorageService,
    file_name: &str,
    data: &[u8],
    user_id: &str,
) -> Result<Received, AppError> {
    let invoice = read_off_thread(data.to_vec()).await?;
    if matches!(invoice.type_code.as_str(), "381" | "396" | "532") || invoice.gross_total <= Decimal::ZERO {
        return Err(AppError::Refused {
            code: "einvoice_credit_note",
            message: "This is a credit note. Book it by hand.".into(),
        });
    }
    let currency = currency::Entity::find()
        .filter(currency::Column::Code.eq(invoice.currency.as_str()))
        .one(db)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::Validation(format!("Add the currency {} first", invoice.currency)))?;
    let german = ChartKind::of(db).await?.is_german();
    // Negative parts cannot be booked as they are; empty ones are left out.
    if invoice.taxes.iter().any(|t| t.basis < Decimal::ZERO || t.amount < Decimal::ZERO) {
        return Err(AppError::Refused {
            code: "einvoice_negative",
            message: "This invoice has negative amounts per VAT rate. Book it by hand.".into(),
        });
    }
    let mut warnings = Vec::new();
    let contact = supplier(db, &invoice, &mut warnings).await?;

    let known = expense::Entity::find()
        .filter(expense::Column::ContactId.eq(contact.id.as_str()))
        .filter(expense::Column::SupplierInvoiceNumber.eq(invoice.number.as_str()))
        .filter(expense::Column::Status.ne("cancelled"))
        .one(db)
        .await
        .map_err(database)?;
    if known.is_some() {
        return Err(AppError::Refused {
            code: "einvoice_known",
            message: format!("Invoice {} of this supplier is already entered.", invoice.number),
        });
    }

    let country = invoice.seller.country.as_deref().unwrap_or_default();
    let parts: Vec<_> = invoice
        .taxes
        .iter()
        .filter(|t| !(t.basis.is_zero() && t.amount.is_zero()))
        .map(|t| part(t, country, german, &mut warnings))
        .collect();
    let net: Decimal = parts.iter().map(|p| p.1).sum();
    let vat: Decimal = parts.iter().map(|p| p.2).sum();
    if (net + vat - invoice.gross_total).abs() > Decimal::new(1, 2) {
        warnings.push("totals_differ");
    }
    if invoice.payable != invoice.gross_total {
        warnings.push("amount_due_differs");
    }
    let company = SettingsService::get_or_create(db).await?;
    if !invoice.buyer.name.is_empty() && plain(&invoice.buyer.name) != plain(&company.legal_name) {
        warnings.push("other_recipient");
    }
    let iban = invoice.iban.as_deref().map(normalize_iban).filter(|i| !i.is_empty());
    // Without an IBAN on the bill, the money goes to the one a person stored.
    let pay_to = iban.clone().or_else(|| contact.iban.as_deref().map(normalize_iban).filter(|i| !i.is_empty()));
    let mut trusted = None;
    if let Some(pay_to) = &pay_to {
        trusted = trusted_by(db, pay_to, &contact, &mut warnings).await?;
    }
    warnings.sort_unstable();
    warnings.dedup();
    if warnings.contains(&"vat_id_differs") {
        trusted = None;
    }
    // These are about who gets the money.
    let doubts: Vec<&str> = warnings.iter().copied()
        .filter(|w| matches!(*w, "iban_differs" | "iban_unverified" | "vat_id_differs"))
        .collect();
    let iban_check = (pay_to.is_some() && trusted.is_none()).then(|| doubts.join(","));
    let confirmed = pay_to.filter(|_| trusted.is_some());

    let first = invoice.lines.first().map(|l| l.name.as_str()).unwrap_or_default();
    let description = format!("{} {}: {first}", invoice.seller.name, invoice.number);
    let due = invoice.due_date.filter(|d| *d >= invoice.issue_date);
    let created = ExpenseService::create(
        db, Some(contact.id), None, description.trim_end_matches([':', ' ']), net, &currency.id, None,
        invoice.issue_date, due, None, Some(user_id.to_string()),
    )
    .await?;
    let single = (parts.len() == 1).then(|| parts[0].0.map(str::to_string)).flatten();
    let mut model: expense::ActiveModel = created.clone().into();
    model.supplier_invoice_number = Set(Some(invoice.number.clone()));
    model.payee_iban = Set(iban);
    model.iban_check = Set(iban_check);
    model.iban_confirmed_by = Set(trusted.map(str::to_string));
    model.confirmed_iban = Set(confirmed);
    model.payment_reference = Set(invoice.payment_reference.clone());
    model.vat_rate_id = Set(single);
    model.vat_amount = Set(vat);
    model.total = Set(net + vat);
    model.update(db).await.map_err(database)?;
    for (position, (rate, net, vat)) in parts.into_iter().enumerate() {
        let part = expense_vat::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            expense_id: Set(created.id.clone()),
            position: Set(position as i32),
            vat_rate_id: Set(rate.map(str::to_string)),
            net: Set(net),
            vat_amount: Set(vat),
        };
        part.insert(db).await.map_err(database)?;
    }

    let mime = if data.starts_with(b"%PDF") { "application/pdf" } else { "application/xml" };
    ExpenseReceiptService::upload(db, storage, &created.id, file_name, data, mime).await?;
    Ok(Received { expense_id: created.id, warnings, invoice })
}

/// The e-invoice kept with an expense, read again from the file.
pub async fn of_expense(
    db: &DatabaseConnection,
    storage: &dyn StorageService,
    expense_id: &str,
) -> Result<Option<EInvoice>, AppError> {
    for receipt in ExpenseReceiptService::list_by_expense(db, expense_id).await? {
        let (_, data) = ExpenseReceiptService::download(db, storage, &receipt.id).await?;
        if let Ok(invoice) = read_off_thread(data).await {
            return Ok(Some(invoice));
        }
    }
    Ok(None)
}

/// Files from strangers are read beside the server's other work.
async fn read_off_thread(data: Vec<u8>) -> Result<EInvoice, AppError> {
    tokio::task::spawn_blocking(move || read(&data))
        .await
        .map_err(|_| AppError::Validation("This file cannot be read".into()))?
}
