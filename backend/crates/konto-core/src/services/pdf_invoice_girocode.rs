//! The QR code for a SEPA credit transfer on EUR invoices, known as GiroCode.
//! European Payments Council, EPC069-12 (version 002 of the code).

use konto_common::error::AppError;
use konto_db::entities::{bank_account, company_setting};
use qrcode::{Color, EcLevel, QrCode};
use rust_decimal::Decimal;

use super::iban::{is_valid_iban, normalize_iban};
use super::pain_001_payment::{clean_bic, is_valid_bic, SEPA_ABROAD};
use super::pdf_common::{iban, text};
use super::qr_bill;

pub(super) struct GiroCode {
    name: String,
    iban: String,
    bic: String,
    total: Decimal,
    reference: String,
}

impl GiroCode {
    /// `None` where the code cannot be used: it needs euros, an amount from
    /// 0.01 to 999999999.99 and an account in the SEPA area. Outside the EEA,
    /// as in Switzerland, the bank's BIC is needed too.
    pub fn new(
        number: &str,
        currency: &str,
        total: Decimal,
        company: &company_setting::Model,
        bank: Option<&bank_account::Model>,
    ) -> Option<Self> {
        let bank = bank?;
        let iban = normalize_iban(&bank.iban);
        let country = iban.get(..2)?;
        let swiss = matches!(country, "CH" | "LI");
        let bic = clean_bic(bank.bic.as_deref()).filter(|b| is_valid_bic(b)).unwrap_or_default();
        let outside_eea = swiss || matches!(country, "AD" | "AL" | "GB" | "MC" | "MD" | "ME" | "MK" | "RS" | "SM" | "VA");
        let amount = Decimal::new(1, 2)..=Decimal::new(99_999_999_999, 2);
        let name: String = company.legal_name.chars().filter(|c| !c.is_control()).take(70).collect();
        let possible = currency == "EUR"
            && amount.contains(&total)
            && is_valid_iban(&iban)
            && (swiss || SEPA_ABROAD.contains(&country))
            && !(outside_eea && bic.is_empty())
            && !name.trim().is_empty();
        let reference = qr_bill::generate_creditor_reference(number);
        possible.then_some(Self { name, iban, bic, total, reference })
    }

    /// The elements in their fixed order; nothing follows the last one.
    fn payload(&self) -> String {
        let amount = format!("EUR{:.2}", self.total);
        // Version, UTF-8, credit transfer; the empty element is the purpose.
        [
            "BCD", "002", "1", "SCT", &self.bic, &self.name, &self.iban, &amount, "",
            &self.reference,
        ]
        .join("\n")
    }

    /// The block on the invoice and the image it uses.
    pub fn build(&self, language: &str) -> Result<(String, Vec<(&'static str, Vec<u8>)>), AppError> {
        let (title, reference) = match language {
            "de" => ("Mit der Banking-App scannen und per SEPA-Überweisung bezahlen (GiroCode).", "Referenz"),
            "fr" => ("Scannez avec votre application bancaire pour payer par virement SEPA.", "Référence"),
            "it" => ("Scansionate con l’app della banca per pagare con bonifico SEPA.", "Riferimento"),
            _ => ("Scan with your banking app to pay by SEPA credit transfer.", "Reference"),
        };
        let lines = [
            format!("IBAN: {}", iban(&self.iban)),
            format!("{reference}: {}", self.reference),
        ];
        let section = format!(
            "\n#v(4mm)\n#block(breakable: false)[#grid(columns: (30mm, 1fr), column-gutter: 4mm, \
             align: horizon,\n  image(\"girocode.png\", width: 30mm),\n  \
             [#text(size: 8pt)[*{}* \\ {} \\ {}]],\n)]\n",
            text(title),
            text(&lines[0]),
            text(&lines[1]),
        );
        Ok((section, vec![("girocode.png", png(&self.payload())?)]))
    }
}

/// Error correction level M, with the quiet zone of four modules.
fn png(payload: &str) -> Result<Vec<u8>, AppError> {
    use image::codecs::png::PngEncoder;
    use image::ImageEncoder;
    let failed = |e: String| AppError::Internal(format!("QR code generation failed: {e}"));
    let code = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M)
        .map_err(|e| failed(e.to_string()))?;
    let (modules, width) = (code.to_colors(), code.width());
    let (scale, quiet) = (10, 4);
    let size = (width + 2 * quiet) * scale;
    let mut pixels = vec![255u8; size * size];
    for (i, _) in modules.iter().enumerate().filter(|(_, m)| **m == Color::Dark) {
        let (x, y) = ((i % width + quiet) * scale, (i / width + quiet) * scale);
        for row in y..y + scale {
            pixels[row * size + x..row * size + x + scale].fill(0);
        }
    }
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(&pixels, size as u32, size as u32, image::ExtendedColorType::L8)
        .map_err(|e| failed(e.to_string()))?;
    Ok(out)
}
