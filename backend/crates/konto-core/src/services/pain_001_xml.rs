//! Writer for pain.001.001.09.ch.03 (Swiss Payment Standards 2026), shared by
//! payroll and supplier payments.

use konto_common::error::AppError;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::Writer;
use rust_decimal::Decimal;
use std::collections::HashSet;
use uuid::Uuid;

use super::iban::{is_valid_iban, normalize_iban};
use super::pain_001_payment::{clean_bic, is_valid_bic, Party, Payment, Remittance};
use super::pain_001_text::{sps_text, unique_reference};
use super::qr_bill::is_qr_iban;

pub struct Debtor {
    pub party: Party,
    pub iban: String,
    pub bic: Option<String>,
    /// Bank clearing number (IID); taken from the IBAN when neither it nor a BIC is known.
    pub clearing_number: Option<String>,
}

pub struct Batch<'a> {
    /// `YYYY-MM-DD`
    pub execution_date: String,
    /// For example `SALA`.
    pub category_purpose: Option<&'a str>,
    /// Ask the bank for one booking per payment instead of one total.
    pub single_booking: bool,
    pub payments: &'a [Payment],
}

pub struct Pain001File {
    pub message_id: String,
    pub xml: Vec<u8>,
}

/// Writes one file with one payment group per currency.
pub fn write_pain_001(debtor: &Debtor, batch: &Batch) -> Result<Pain001File, AppError> {
    let iban = normalize_iban(&debtor.iban);
    if !is_valid_iban(&iban) || is_qr_iban(&iban) {
        return Err(AppError::Validation(
            "The bank account to pay from needs a valid IBAN that is not a QR-IBAN".into(),
        ));
    }
    if !debtor.party.is_complete() {
        return Err(AppError::Validation(
            "Company name, town and two-letter country code are needed in the company settings".into(),
        ));
    }
    let bic = clean_bic(debtor.bic.as_deref());
    if bic.as_deref().is_some_and(|b| !is_valid_bic(b)) {
        return Err(AppError::Validation("The BIC of the bank account to pay from is not valid".into()));
    }
    let clearing = debtor.clearing_number.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if bic.is_none() && clearing.is_none() && !matches!(&iban[..2], "CH" | "LI") {
        return Err(AppError::Validation("The bank account to pay from needs a BIC".into()));
    }
    for p in batch.payments {
        p.check().map_err(|e| {
            AppError::Validation(format!("{} ({}): {}", p.creditor.name, p.end_to_end_id, e.message()))
        })?;
    }

    let message_id = new_id();
    let mut x = Xml::new()?;
    x.open("CstmrCdtTrfInitn")?;
    x.open("GrpHdr")?;
    x.leaf("MsgId", &message_id)?;
    x.leaf("CreDtTm", &chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string())?;
    x.totals(batch.payments.iter())?;
    x.open("InitgPty")?;
    x.leaf("Nm", &sps_text(&debtor.party.name, 140))?;
    x.close("InitgPty")?;
    x.close("GrpHdr")?;

    let mut taken = HashSet::new();
    for currency in ["CHF", "EUR"] {
        let group: Vec<&Payment> = batch.payments.iter().filter(|p| p.currency == currency).collect();
        if group.is_empty() {
            continue;
        }
        x.open("PmtInf")?;
        x.leaf("PmtInfId", &new_id())?;
        x.leaf("PmtMtd", "TRF")?;
        if batch.single_booking {
            x.leaf("BtchBookg", "false")?;
        }
        x.totals(group.iter().copied())?;
        if let Some(code) = batch.category_purpose {
            x.nested(&["PmtTpInf", "CtgyPurp", "Cd"], code)?;
        }
        x.nested(&["ReqdExctnDt", "Dt"], &batch.execution_date)?;
        x.party("Dbtr", &debtor.party, 140)?;
        x.nested(&["DbtrAcct", "Id", "IBAN"], &iban)?;
        // BIC and clearing number must not be sent together.
        if let Some(bic) = &bic {
            x.nested(&["DbtrAgt", "FinInstnId", "BICFI"], bic)?;
        } else {
            let tags = ["DbtrAgt", "FinInstnId", "ClrSysMmbId"];
            for tag in tags {
                x.open(tag)?;
            }
            x.nested(&["ClrSysId", "Cd"], "CHBCC")?;
            x.leaf("MmbId", clearing.unwrap_or(&iban[4..9]))?;
            for tag in tags.iter().rev() {
                x.close(tag)?;
            }
        }
        for payment in group {
            x.payment(payment, &unique_reference(&payment.end_to_end_id, &mut taken))?;
        }
        x.close("PmtInf")?;
    }
    x.close("CstmrCdtTrfInitn")?;
    x.close("Document")?;
    Ok(Pain001File { message_id, xml: x.0.into_inner() })
}

/// 32 characters; with hyphens a UUID is longer than the 35 that are allowed.
fn new_id() -> String {
    Uuid::new_v4().simple().to_string()
}

struct Xml(Writer<Vec<u8>>);

impl Xml {
    fn new() -> Result<Self, AppError> {
        let mut x = Self(Writer::new(Vec::new()));
        x.event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
        let mut doc = BytesStart::new("Document");
        doc.push_attribute(("xmlns", "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09"));
        x.event(Event::Start(doc))?;
        Ok(x)
    }

    fn event(&mut self, event: Event) -> Result<(), AppError> {
        self.0.write_event(event).map_err(|e| AppError::Internal(e.to_string()))
    }

    fn open(&mut self, tag: &str) -> Result<(), AppError> {
        self.event(Event::Start(BytesStart::new(tag)))
    }

    fn close(&mut self, tag: &str) -> Result<(), AppError> {
        self.event(Event::End(BytesEnd::new(tag)))
    }

    fn leaf(&mut self, tag: &str, value: &str) -> Result<(), AppError> {
        self.nested(&[tag], value)
    }

    fn nested(&mut self, tags: &[&str], value: &str) -> Result<(), AppError> {
        for tag in tags {
            self.open(tag)?;
        }
        self.event(Event::Text(BytesText::new(value)))?;
        for tag in tags.iter().rev() {
            self.close(tag)?;
        }
        Ok(())
    }

    fn totals<'a>(&mut self, payments: impl Iterator<Item = &'a Payment>) -> Result<(), AppError> {
        let amounts: Vec<Decimal> = payments.map(|p| p.amount).collect();
        self.leaf("NbOfTxs", &amounts.len().to_string())?;
        self.leaf("CtrlSum", &format!("{:.2}", amounts.iter().sum::<Decimal>()))
    }

    fn party(&mut self, tag: &str, p: &Party, name_length: usize) -> Result<(), AppError> {
        self.open(tag)?;
        self.leaf("Nm", &sps_text(&p.name, name_length))?;
        self.open("PstlAdr")?;
        for (tag, value, length) in [
            ("StrtNm", &p.street, 70),
            ("PstCd", &p.postal_code, 16),
            ("TwnNm", &p.city, 35),
        ] {
            let value = sps_text(value, length);
            if !value.is_empty() {
                self.leaf(tag, &value)?;
            }
        }
        self.leaf("Ctry", &p.country.trim().to_uppercase())?;
        self.close("PstlAdr")?;
        self.close(tag)
    }

    fn payment(&mut self, p: &Payment, end_to_end_id: &str) -> Result<(), AppError> {
        self.open("CdtTrfTxInf")?;
        self.open("PmtId")?;
        self.leaf("InstrId", &new_id())?;
        self.leaf("EndToEndId", end_to_end_id)?;
        self.close("PmtId")?;
        if p.is_sepa() {
            self.nested(&["PmtTpInf", "SvcLvl", "Cd"], "SEPA")?;
        }
        self.open("Amt")?;
        let mut amount = BytesStart::new("InstdAmt");
        amount.push_attribute(("Ccy", p.currency.as_str()));
        self.event(Event::Start(amount))?;
        self.event(Event::Text(BytesText::new(&format!("{:.2}", p.amount))))?;
        self.close("InstdAmt")?;
        self.close("Amt")?;
        if let Some(bic) = clean_bic(p.bic.as_deref()) {
            self.nested(&["CdtrAgt", "FinInstnId", "BICFI"], &bic)?;
        }
        self.party("Cdtr", &p.creditor, if p.is_sepa() { 70 } else { 140 })?;
        self.nested(&["CdtrAcct", "Id", "IBAN"], &p.iban)?;
        self.open("RmtInf")?;
        match &p.remittance {
            Remittance::Message(text) => self.leaf("Ustrd", &sps_text(text, 140))?,
            Remittance::Qrr(r) => self.reference("Prtry", "QRR", r)?,
            Remittance::Scor(r) => self.reference("Cd", "SCOR", r)?,
        }
        self.close("RmtInf")?;
        self.close("CdtTrfTxInf")
    }

    fn reference(&mut self, tag: &str, kind: &str, reference: &str) -> Result<(), AppError> {
        self.open("Strd")?;
        self.open("CdtrRefInf")?;
        self.open("Tp")?;
        self.nested(&["CdOrPrtry", tag], kind)?;
        if kind == "SCOR" {
            self.leaf("Issr", "ISO")?;
        }
        self.close("Tp")?;
        self.leaf("Ref", reference)?;
        self.close("CdtrRefInf")?;
        self.close("Strd")
    }
}
