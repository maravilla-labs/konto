//! Electronic invoices as of EN 16931: XRechnung (UBL or CII) and ZUGFeRD or
//! Factur-X (CII inside a PDF).

mod cii;
pub mod issue;
mod pdf;
mod pdf_limits;
pub mod receive;
mod ubl;
mod write;
mod xml;
pub(crate) mod zugferd;

pub use write::Profile;

use chrono::NaiveDate;
use konto_common::error::AppError;
use rust_decimal::Decimal;
use serde::Serialize;
use std::str::FromStr;

/// Larger than any invoice; scans inside a PDF stay well below.
pub const LARGEST_FILE: usize = 10 * 1024 * 1024;
/// The XML of an invoice with thousands of lines stays below this.
pub const LARGEST_XML: usize = 5 * 1024 * 1024;

fn too_large() -> AppError {
    AppError::Validation("This file is too large for an invoice".into())
}

#[derive(Debug, Default, Serialize)]
pub struct Party {
    pub name: String,
    pub street: Option<String>,
    pub postal_code: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Line {
    pub name: String,
    pub quantity: Option<Decimal>,
    pub net: Decimal,
}

/// One entry of the VAT breakdown.
#[derive(Debug, Serialize)]
pub struct Tax {
    /// UNTDID 5305: S, Z, E, AE, K, G, O ...
    pub category: String,
    pub rate: Decimal,
    pub basis: Decimal,
    pub amount: Decimal,
}

#[derive(Debug, Serialize)]
pub struct EInvoice {
    pub number: String,
    /// 381 and friends are credit notes
    pub type_code: String,
    pub issue_date: NaiveDate,
    pub due_date: Option<NaiveDate>,
    pub delivery_date: Option<NaiveDate>,
    pub currency: String,
    pub seller: Party,
    pub buyer: Party,
    pub lines: Vec<Line>,
    pub taxes: Vec<Tax>,
    pub net_total: Decimal,
    pub tax_total: Decimal,
    pub gross_total: Decimal,
    pub payable: Decimal,
    pub iban: Option<String>,
    pub payment_reference: Option<String>,
}

fn missing(what: &str) -> AppError {
    AppError::Validation(format!("The e-invoice has no {what}"))
}

/// An amount as XML writes it. Beyond a trillion it is no invoice, and sums of
/// such numbers would overflow.
fn decimal(value: Option<String>) -> Option<Decimal> {
    let limit = Decimal::from(1_000_000_000_000_i64);
    value.and_then(|v| Decimal::from_str(v.trim()).ok()).filter(|d| d.abs() <= limit)
}

fn date(value: Option<String>, format: &str) -> Option<NaiveDate> {
    value.and_then(|v| NaiveDate::parse_from_str(v.trim(), format).ok())
}

/// Reads an XML e-invoice, or the one inside a PDF.
pub fn read(data: &[u8]) -> Result<EInvoice, AppError> {
    if data.len() > LARGEST_FILE {
        return Err(too_large());
    }
    let inside;
    let xml = if data.starts_with(b"%PDF") {
        inside = pdf::embedded_invoice(data)?;
        inside.as_slice()
    } else {
        data
    };
    if xml.len() > LARGEST_XML {
        return Err(too_large());
    }
    let root = xml::parse(xml)?;
    let mut invoice = match root.name.as_str() {
        "CrossIndustryInvoice" => cii::read(&root)?,
        "Invoice" | "CreditNote" => ubl::read(&root)?,
        _ => return Err(AppError::Validation("This XML file is not an e-invoice".into())),
    };
    shorten(&mut invoice);
    if invoice.number.is_empty() || invoice.seller.name.is_empty() {
        return Err(missing("number or seller"));
    }
    Ok(invoice)
}

/// Texts go into names and descriptions; nobody's name is pages long.
fn shorten(invoice: &mut EInvoice) {
    let cut = |text: &mut String, most: usize| {
        if let Some((end, _)) = text.char_indices().nth(most) {
            text.truncate(end);
        }
    };
    cut(&mut invoice.number, 100);
    cut(&mut invoice.currency, 3);
    for party in [&mut invoice.seller, &mut invoice.buyer] {
        cut(&mut party.name, 200);
        let optional = [&mut party.street, &mut party.postal_code, &mut party.city, &mut party.country, &mut party.vat_id, &mut party.tax_number];
        optional.into_iter().flatten().for_each(|t| cut(t, 200));
    }
    [&mut invoice.iban, &mut invoice.payment_reference].into_iter().flatten().for_each(|t| cut(t, 140));
    invoice.lines.iter_mut().for_each(|line| cut(&mut line.name, 300));
    invoice.taxes.iter_mut().for_each(|tax| cut(&mut tax.category, 3));
}
