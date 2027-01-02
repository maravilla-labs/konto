//! One payment order and the checks it has to pass before it goes into a file.

use rust_decimal::Decimal;

use super::iban::{is_valid_iban, normalize_iban};
use super::qr_bill::{is_qr_iban, verify_creditor_reference, verify_qrr_reference};

/// EPC409-09 v8.0, without CH and LI: EUR to those runs as a domestic payment.
pub(super) const SEPA_ABROAD: &[&str] = &[
    "AD", "AL", "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GB", "GR",
    "HR", "HU", "IE", "IS", "IT", "LT", "LU", "LV", "MC", "MD", "ME", "MK", "MT", "NL", "NO",
    "PL", "PT", "RO", "RS", "SE", "SI", "SK", "SM", "VA",
];

#[derive(Debug, Clone, Default)]
pub struct Party {
    pub name: String,
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub country: String,
}

impl Party {
    /// Town and country are mandatory in a structured address.
    pub fn is_complete(&self) -> bool {
        let country = self.country.trim();
        !self.name.trim().is_empty()
            && !self.city.trim().is_empty()
            && country.len() == 2
            && country.chars().all(|c| c.is_ascii_alphabetic())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Remittance {
    Qrr(String),
    Scor(String),
    Message(String),
}

impl Remittance {
    /// A QR-IBAN needs a QR reference and nothing else may carry one; `RF` plus
    /// check digits is a creditor reference; everything else is a message.
    pub fn new(iban: &str, reference: &str, fallback: &str) -> Result<Self, PaymentProblem> {
        let compact = normalize_iban(reference);
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        if is_qr_iban(iban) {
            return if verify_qrr_reference(&compact) {
                Ok(Self::Qrr(compact))
            } else {
                Err(PaymentProblem::QrReference)
            };
        }
        if compact.len() == 27 && digits(&compact) {
            return Err(PaymentProblem::QrIbanNeeded);
        }
        if compact.starts_with("RF") && compact.get(2..4).is_some_and(digits) {
            let ok = compact.chars().all(|c| c.is_ascii_alphanumeric())
                && verify_creditor_reference(&compact);
            return if ok { Ok(Self::Scor(compact)) } else { Err(PaymentProblem::ScorReference) };
        }
        let text = if reference.trim().is_empty() { fallback } else { reference };
        Ok(Self::Message(text.to_string()))
    }
}

#[derive(Debug, Clone)]
pub struct Payment {
    pub end_to_end_id: String,
    pub amount: Decimal,
    pub currency: String,
    pub creditor: Party,
    pub iban: String,
    pub bic: Option<String>,
    pub remittance: Remittance,
}

/// Why a payment cannot be sent. `code` is translated in the frontend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaymentProblem {
    Payee,
    IbanMissing,
    IbanInvalid,
    /// Brought by a received invoice and not yet confirmed by a person
    IbanUnconfirmed,
    QrReference,
    QrIbanNeeded,
    ScorReference,
    Address,
    Currency,
    Amount,
    Bic,
}

impl PaymentProblem {
    pub fn code(self) -> &'static str {
        self.texts().0
    }

    pub fn message(self) -> &'static str {
        self.texts().1
    }

    fn texts(self) -> (&'static str, &'static str) {
        match self {
            Self::Payee => ("payee", "no supplier or employee to pay"),
            Self::IbanMissing => ("iban_missing", "the IBAN is missing"),
            Self::IbanInvalid => ("iban_invalid", "the IBAN is not valid"),
            Self::IbanUnconfirmed => ("iban_unconfirmed", "confirm the IBAN of the received invoice first"),
            Self::QrReference => ("qr_reference", "a QR-IBAN needs a valid 27-digit QR reference"),
            Self::QrIbanNeeded => ("qr_iban_needed", "a QR reference needs the QR-IBAN of the bill"),
            Self::ScorReference => ("scor_reference", "the creditor reference (RF) is not valid"),
            Self::Address => ("address", "name, town or two-letter country code is missing"),
            Self::Currency => ("currency", "only CHF and EUR can be exported"),
            Self::Amount => ("amount", "the amount cannot be paid"),
            Self::Bic => ("bic", "the BIC is not valid"),
        }
    }
}

impl Payment {
    pub fn check(&self) -> Result<(), PaymentProblem> {
        if self.iban.is_empty() {
            return Err(PaymentProblem::IbanMissing);
        }
        if !is_valid_iban(&self.iban) {
            return Err(PaymentProblem::IbanInvalid);
        }
        if is_qr_iban(&self.iban) != matches!(self.remittance, Remittance::Qrr(_)) {
            return Err(PaymentProblem::QrReference);
        }
        if !self.creditor.is_complete() {
            return Err(PaymentProblem::Address);
        }
        if !matches!(self.currency.as_str(), "CHF" | "EUR") {
            return Err(PaymentProblem::Currency);
        }
        // The lower of the two limits (SEPA) applies to both currencies.
        if self.amount < Decimal::new(1, 2) || self.amount > Decimal::new(99_999_999_999, 2) {
            return Err(PaymentProblem::Amount);
        }
        if clean_bic(self.bic.as_deref()).is_some_and(|b| !is_valid_bic(&b)) {
            return Err(PaymentProblem::Bic);
        }
        Ok(())
    }

    pub fn is_sepa(&self) -> bool {
        self.currency == "EUR" && self.iban.get(..2).is_some_and(|c| SEPA_ABROAD.contains(&c))
    }
}

pub fn clean_bic(bic: Option<&str>) -> Option<String> {
    bic.map(normalize_iban).filter(|b| !b.is_empty())
}

pub fn is_valid_bic(bic: &str) -> bool {
    matches!(bic.len(), 8 | 11)
        && bic.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && bic[4..6].chars().all(|c| c.is_ascii_uppercase())
}
