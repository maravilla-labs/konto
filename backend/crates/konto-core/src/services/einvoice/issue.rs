//! The e-invoice of an issued invoice or credit note of a German company.

use konto_common::error::AppError;
use konto_db::entities::{bank_account, company_setting, contact, credit_note, currency, invoice, vat_rate};
use konto_db::repository::credit_note_repo::CreditNoteRepo;
use konto_db::repository::invoice_repo::InvoiceRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::write::{xml, Document, Item, Profile, Seller, VatGroup};
use super::Party;
use crate::services::books_service::german_company;
use crate::services::country;
use crate::services::german_invoice;
use crate::services::pdf_common::currency_of;
use crate::services::qr_bill;
use crate::services::sales_booking::round;

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// One line of either kind of document.
struct Source {
    description: String,
    quantity: Decimal,
    unit_price: Decimal,
    net: Decimal,
    vat: Decimal,
    rate_id: Option<String>,
    discounted: bool,
}

fn category(company: &company_setting::Model, rate: Option<&vat_rate::Model>) -> &'static str {
    let Some(rate) = rate else { return "E" };
    match rate.vat_category.as_str() {
        _ if company.vat_method == "exempt" => "E",
        "zero_eu_supply" => "K",
        "zero_export" => "G",
        "zero_reverse_charge" | "zero_reverse_charge_domestic" => "AE",
        "zero_outside" => "O",
        "exempt" | "small_business" => "E",
        _ if rate.rate.is_zero() => "Z",
        _ => "S",
    }
}

fn text(value: &Option<String>) -> Option<String> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}

/// What the XML needs beyond what issuing already asks for.
fn gaps(document: &Document, profile: Profile) -> Result<(), AppError> {
    let mut gaps = Vec::new();
    let mut need = |missing: bool, key: &'static str, what: &str| {
        if missing {
            gaps.push(format!("[{key}] {what}"));
        }
    };
    let buyer = &document.buyer;
    need(buyer.city.is_none() || buyer.country.is_none(), "customer_address", "the customer's address is incomplete");
    need(document.taxes.iter().any(|t| t.category == "O") && document.taxes.len() > 1, "outside_mixed",
        "services not taxable in Germany need an invoice of their own");
    if profile == Profile::XRechnung {
        need(document.seller.phone.is_none() || document.seller.email.is_none(), "company_contact",
            "your company's phone number and e-mail address are missing");
        need(document.buyer_email.is_none(), "customer_email", "the customer's e-mail address is missing");
        need(document.iban.is_none(), "bank_account", "no bank account is set up");
    }
    if gaps.is_empty() {
        return Ok(());
    }
    Err(AppError::Refused {
        code: "einvoice_incomplete",
        message: format!("An e-invoice cannot be made yet. {}", gaps.join("; ")),
    })
}

async fn bank(db: &DatabaseConnection, id: Option<&str>, currency_id: Option<&str>) -> Result<Option<bank_account::Model>, AppError> {
    let currency = currency_of(db, currency_id).await?;
    let chosen = id.map(str::to_string).or(currency.default_bank_account_id);
    let found = match chosen {
        Some(id) => bank_account::Entity::find_by_id(id).one(db).await,
        None => bank_account::Entity::find().filter(bank_account::Column::IsDefault.eq(true)).one(db).await,
    };
    found.map_err(database)
}

/// Fills in parties, lines and the tax breakdown.
async fn complete(
    db: &DatabaseConnection,
    company: &company_setting::Model,
    contact: contact::Model,
    sources: Vec<Source>,
    mut document: Document,
) -> Result<Document, AppError> {
    let rates = vat_rate::Entity::find().all(db).await.map_err(database)?;
    for source in sources {
        let rate = rates.iter().find(|r| Some(&r.id) == source.rate_id.as_ref()).cloned();
        let category = category(company, rate.as_ref());
        let percent = if category == "S" { rate.as_ref().map(|r| r.rate).unwrap_or_default() } else { Decimal::ZERO };
        let reason = (!matches!(category, "S" | "Z"))
            .then(|| german_invoice::notices(company, std::slice::from_ref(&rate), "de").first().copied().map(String::from))
            .flatten();
        match document.taxes.iter_mut().find(|t| t.category == category && t.rate == percent) {
            Some(group) => {
                group.basis += source.net;
                group.amount += source.vat;
            }
            None => document.taxes.push(VatGroup { category, rate: percent, basis: source.net, amount: source.vat, reason }),
        }
        let (quantity, price) = (source.quantity, source.unit_price);
        let discount = if source.discounted { round(quantity * price) - source.net } else { Decimal::ZERO };
        let (name, rest) = source.description.trim().split_once('\n').unwrap_or((source.description.trim(), ""));
        document.items.push(Item {
            name: name.trim().to_string(),
            description: Some(rest.trim().to_string()).filter(|r| !r.is_empty()),
            quantity,
            price,
            discount,
            net: source.net,
            category,
            rate: percent,
        });
    }
    document.buyer = Party {
        name: contact.name1.trim().to_string(),
        street: text(&contact.address),
        postal_code: text(&contact.postal_code),
        city: text(&contact.city),
        country: text(&contact.country).map(|c| country::code(&c)),
        vat_id: text(&contact.vat_number).map(|v| v.replace(' ', "")),
        tax_number: None,
    };
    document.buyer_email = text(&contact.email);
    if document.buyer_reference.is_empty() {
        document.buyer_reference = text(&contact.customer_number).unwrap_or_else(|| document.number.clone());
    }
    Ok(document)
}

/// The document with everything the company itself contributes.
fn blank(company: &company_setting::Model, bank: Option<bank_account::Model>) -> Document {
    let managing = company.managing_directors.as_deref().and_then(|m| m.split([',', ';']).next()).map(str::trim);
    let name = company.legal_name.trim().to_string();
    Document {
        type_code: "380",
        number: String::new(),
        issue_date: Default::default(),
        due_date: None,
        delivery: None,
        currency: String::new(),
        buyer_reference: String::new(),
        preceding: None,
        seller: Seller {
            contact: managing.filter(|m| !m.is_empty()).map_or_else(|| name.clone(), str::to_string),
            party: Party {
                name,
                street: Some(company.street.clone()),
                postal_code: Some(company.postal_code.clone()),
                city: Some(company.city.clone()),
                country: Some(country::code(&company.country)),
                vat_id: text(&company.vat_number).map(|v| v.replace(' ', "")),
                tax_number: text(&company.tax_number),
            },
            phone: text(&company.phone),
            email: text(&company.email),
            register_number: text(&company.register_number),
        },
        buyer: Party::default(),
        buyer_email: None,
        items: Vec::new(),
        taxes: Vec::new(),
        net: Decimal::ZERO,
        tax: Decimal::ZERO,
        total: Decimal::ZERO,
        iban: bank.as_ref().map(|b| b.iban.replace(' ', "")).filter(|i| !i.is_empty()),
        bic: bank.and_then(|b| text(&b.bic)),
        payment_reference: String::new(),
        notes: german_invoice::register_line(company).into_iter().collect(),
    }
}

async fn company(db: &DatabaseConnection) -> Result<company_setting::Model, AppError> {
    german_company(db)
        .await?
        .ok_or_else(|| AppError::Validation("E-invoices are made for German companies".into()))
}

async fn contact_of(db: &DatabaseConnection, id: &str) -> Result<contact::Model, AppError> {
    contact::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Contact not found".into()))
}

async fn currency_code(db: &DatabaseConnection, id: Option<&str>) -> Result<String, AppError> {
    let found: currency::Model = currency_of(db, id).await?;
    Ok(found.code)
}

pub async fn invoice_xml(db: &DatabaseConnection, id: &str, profile: Profile) -> Result<String, AppError> {
    let company = company(db).await?;
    let inv: invoice::Model = InvoiceRepo::find_by_id(db, id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Invoice not found".into()))?;
    let number = inv.invoice_number.clone().ok_or_else(|| AppError::Validation("Issue the invoice first".into()))?;
    let lines = InvoiceRepo::find_lines_by_invoice(db, id).await.map_err(database)?;
    let sources = lines
        .into_iter()
        .map(|l| Source {
            description: l.description,
            quantity: l.quantity,
            unit_price: l.unit_price,
            net: l.line_total,
            vat: l.vat_amount,
            rate_id: l.vat_rate_id,
            discounted: l.discount_percent.is_some_and(|d| !d.is_zero()),
        })
        .collect();
    let bank = bank(db, inv.bank_account_id.as_deref(), inv.currency_id.as_deref()).await?;
    let mut document = blank(&company, bank);
    // The same reference as in the GiroCode on the PDF.
    document.payment_reference = qr_bill::generate_creditor_reference(&number);
    document.number = number;
    document.issue_date = inv.issue_date;
    document.due_date = Some(inv.due_date);
    document.delivery = inv.service_date.map(|from| (from, inv.service_date_end.filter(|to| *to != from)));
    document.currency = currency_code(db, inv.currency_id.as_deref()).await?;
    (document.net, document.tax, document.total) = (inv.subtotal, inv.vat_amount, inv.total);
    let contact = contact_of(db, &inv.contact_id).await?;
    let document = complete(db, &company, contact, sources, document).await?;
    gaps(&document, profile)?;
    Ok(xml(&document, profile))
}

pub async fn credit_note_xml(db: &DatabaseConnection, id: &str, profile: Profile) -> Result<String, AppError> {
    let company = company(db).await?;
    let note: credit_note::Model = CreditNoteRepo::find_by_id(db, id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Credit note not found".into()))?;
    let number = note.credit_note_number.clone().ok_or_else(|| AppError::Validation("Issue the credit note first".into()))?;
    let lines = CreditNoteRepo::find_lines_by_credit_note(db, id).await.map_err(database)?;
    let sources = lines
        .into_iter()
        .map(|l| Source {
            description: l.description,
            quantity: l.quantity,
            unit_price: l.unit_price,
            net: l.line_total,
            vat: l.vat_amount,
            rate_id: l.vat_rate_id,
            discounted: false,
        })
        .collect();
    let bank = bank(db, None, note.currency_id.as_deref()).await?;
    let mut document = blank(&company, bank);
    document.type_code = "381";
    document.number = number;
    document.issue_date = note.issue_date;
    document.currency = currency_code(db, note.currency_id.as_deref()).await?;
    (document.net, document.tax, document.total) = (note.total - note.vat_amount, note.vat_amount, note.total);
    if let Some(invoice_id) = &note.invoice_id {
        let original = InvoiceRepo::find_by_id(db, invoice_id).await.map_err(database)?;
        document.preceding = original.and_then(|i| Some((i.invoice_number?, i.issue_date)));
    }
    let contact = contact_of(db, &note.contact_id).await?;
    let document = complete(db, &company, contact, sources, document).await?;
    gaps(&document, profile)?;
    Ok(xml(&document, profile))
}
