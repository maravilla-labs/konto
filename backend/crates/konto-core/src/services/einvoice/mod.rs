//! Electronic invoices as of EN 16931: XRechnung (UBL or CII) and ZUGFeRD or
//! Factur-X (CII inside a PDF).

mod cii;
mod pdf;
pub mod receive;
mod ubl;
mod xml;

use chrono::NaiveDate;
use konto_common::error::AppError;
use rust_decimal::Decimal;
use serde::Serialize;
use std::str::FromStr;

/// Larger than any invoice; scans inside a PDF stay well below.
pub const LARGEST_FILE: usize = 10 * 1024 * 1024;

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

/// An amount as XML writes it.
fn decimal(value: Option<String>) -> Option<Decimal> {
    value.and_then(|v| Decimal::from_str(v.trim()).ok())
}

fn date(value: Option<String>, format: &str) -> Option<NaiveDate> {
    value.and_then(|v| NaiveDate::parse_from_str(v.trim(), format).ok())
}

/// Reads an XML e-invoice, or the one inside a PDF.
pub fn read(data: &[u8]) -> Result<EInvoice, AppError> {
    if data.len() > LARGEST_FILE {
        return Err(AppError::Validation("This file is too large for an invoice".into()));
    }
    let inside;
    let xml = if data.starts_with(b"%PDF") {
        inside = pdf::embedded_invoice(data)?;
        inside.as_slice()
    } else {
        data
    };
    let root = xml::parse(xml)?;
    let invoice = match root.name.as_str() {
        "CrossIndustryInvoice" => cii::read(&root)?,
        "Invoice" | "CreditNote" => ubl::read(&root)?,
        _ => return Err(AppError::Validation("This XML file is not an e-invoice".into())),
    };
    if invoice.number.is_empty() || invoice.seller.name.is_empty() {
        return Err(missing("number or seller"));
    }
    Ok(invoice)
}
