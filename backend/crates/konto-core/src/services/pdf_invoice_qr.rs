//! The Swiss QR bill below an invoice (SIX IG QR-bill v2.3).

use konto_common::error::AppError;
use konto_db::entities::{bank_account, company_setting, contact};
use rust_decimal::Decimal;

use super::country;
use super::pdf_common::{iban, money_qr, text};
use super::pdf_invoice_labels::InvoiceLabels;
use super::qr_bill::{self, QrCreditor, QrDebtor, QrReferenceInfo};

/// Official SIX scissors perforation symbol PNG per IG QR-bill v2.3 §3.7
const SCISSORS_PNG: &[u8] = include_bytes!("../../assets/Scissors_symbol.png");

/// Crop the bottom portion of the scissors PNG (where the actual symbol is).
/// The source image is 4961×1109 with content at rows ~880-1010.
fn crop_scissors_png() -> Result<Vec<u8>, AppError> {
    use image::codecs::png::PngEncoder;
    use image::ImageEncoder;
    let img = image::load_from_memory(SCISSORS_PNG)
        .map_err(|e| AppError::Internal(format!("Scissors PNG load failed: {e}")))?;
    let cropped = img.crop_imm(0, 860, img.width(), 160);
    let mut buf = Vec::new();
    let encoder = PngEncoder::new(&mut buf);
    encoder.write_image(
        cropped.to_rgba8().as_raw(),
        cropped.width(),
        cropped.height(),
        image::ExtendedColorType::Rgba8,
    ).map_err(|e| AppError::Internal(format!("Scissors crop failed: {e}")))?;
    Ok(buf)
}

pub(super) struct QrBill<'a> {
    pub number: &'a str,
    pub is_draft: bool,
    pub currency: &'a str,
    pub total: Decimal,
    pub company: &'a company_setting::Model,
    pub contact: &'a contact::Model,
    iban: String,
}

impl<'a> QrBill<'a> {
    /// `None` where the standard has no QR bill: it needs an account in
    /// Switzerland or Liechtenstein, francs or euros, and an amount to pay.
    pub fn new(
        (number, is_draft): (&'a str, bool),
        currency: &'a str,
        total: Decimal,
        company: &'a company_setting::Model,
        contact: &'a contact::Model,
        bank: Option<&bank_account::Model>,
    ) -> Option<Self> {
        let bank = bank?;
        // A QR-IBAN takes a QR reference, a regular IBAN a creditor reference.
        let qr_iban = bank.qr_iban.as_deref().filter(|i| !i.trim().is_empty());
        let iban = qr_iban.unwrap_or(&bank.iban).replace(' ', "").to_uppercase();
        let possible = (iban.starts_with("CH") || iban.starts_with("LI"))
            && matches!(currency, "CHF" | "EUR")
            && total > Decimal::ZERO;
        possible.then_some(Self { number, is_draft, currency, total, company, contact, iban })
    }

    /// The section of the document and the images it uses.
    pub fn build(&self, labels: &InvoiceLabels) -> Result<(String, Vec<(&'static str, Vec<u8>)>), AppError> {
        let (creditor, debtor) = self.parties();
        let reference = qr_bill::build_reference(&self.iban, self.number, self.is_draft);
        let payload = qr_bill::generate_spc_payload(
            &creditor, &debtor, &format!("{:.2}", self.total), self.currency,
            &reference.ref_type, &reference.reference, self.number,
        );
        let images = vec![
            ("qrcode.png", qr_bill::generate_qr_png(&payload)?),
            ("scissors.png", crop_scissors_png()?),
        ];
        Ok((section(self, labels, &creditor, &debtor, &reference), images))
    }

    fn parties(&self) -> (QrCreditor, QrDebtor) {
        let (s, c) = (self.company, self.contact);
        let some = |v: &Option<String>| v.clone().unwrap_or_default();
        let code = |v: &str| match country::code(v) {
            code if code.is_empty() => "CH".to_string(),
            code => code,
        };
        let creditor = QrCreditor {
            iban: self.iban.clone(),
            name: s.legal_name.clone(),
            street: s.street.clone(),
            postal_code: s.postal_code.clone(),
            city: s.city.clone(),
            country: code(&s.country),
        };
        let debtor = QrDebtor {
            name: format!("{} {}", c.name1, some(&c.name2)).trim().to_string(),
            street: some(&c.address),
            postal_code: some(&c.postal_code),
            city: some(&c.city),
            country: code(&some(&c.country)),
        };
        (creditor, debtor)
    }
}

fn section(
    data: &QrBill,
    labels: &InvoiceLabels,
    creditor: &QrCreditor,
    debtor: &QrDebtor,
    reference: &QrReferenceInfo,
) -> String {
    // Abroad the country code goes before the postal code.
    let abroad = if debtor.country == "CH" { String::new() } else { format!("{}-", debtor.country) };
    let debtor_postal_city = format!("{abroad}{} {}", debtor.postal_code, debtor.city);

    // SIX IG QR-bill v2.3 §3: Receipt 62×105mm + Payment Part 148×105mm = 210×105mm
    // §3.4: Only Helvetica, Arial, Frutiger, Liberation Sans
    // §3.7: PDF format — lines (not perforation) with scissors on BOTH horizontal AND vertical
    // #place(bottom) ensures the 105mm box is flush with page bottom (no spacing overflow)
    format!(r##"
// === QR-bill page — SIX IG QR-bill v2.3 ===
#set page(paper: "a4", margin: 0mm)
#set text(font: ("Helvetica", "Arial", "Frutiger", "Liberation Sans"))
// Place QR-bill at exact bottom of page to prevent spacing overflow
#place(bottom + left)[
  #set block(spacing: 0pt)
  #set par(spacing: 0pt)
  // Horizontal perforation with official scissors symbol (§3.7)
  #image("scissors.png", width: 100%)
  // QR-bill slip: 210 × 105mm (§3.3)
  #box(width: 210mm, height: 105mm)[
    // Vertical line between Receipt and Payment Part (§3.7)
    // Scissors at top of vertical line, rotated to point downward
    #place(dx: 60.5mm, dy: 0mm)[
      #rotate(-90deg, origin: center + horizon)[#text(size: 5pt, font: "Zapf Dingbats")[✂]]
    ]
    #place(dx: 62mm, dy: 3.5mm)[
      #line(start: (0pt, 0pt), end: (0pt, 101.5mm), stroke: (thickness: 0.5pt, paint: luma(120), dash: "dashed"))
    ]
    #grid(columns: (62mm, 148mm),
      // ═══ EMPFANGSSCHEIN (Receipt) — 62 × 105mm (§3.6) ═══
      // §3.4: Title 11pt bold, headings 6pt bold, values 8pt
      box(width: 62mm, height: 105mm, inset: (x: 5mm, y: 5mm))[
        #text(size: 11pt, weight: "bold")[{receipt_label}]
        #v(5mm)
        // Bereich Angaben — Receipt info area (§3.6.2)
        #text(size: 6pt, weight: "bold")[{account_payable_to_label}]
        #v(1mm)
        #text(size: 8pt)[
          {iban}\
          {creditor_name}\
          {creditor_street}\
          {creditor_postal} {creditor_city}
        ]
        #v(3mm)
        #text(size: 6pt, weight: "bold")[{reference_label}]
        #v(1mm)
        #text(size: 8pt)[{reference}]
        #v(3mm)
        #text(size: 6pt, weight: "bold")[{payable_by_label}]
        #v(1mm)
        #text(size: 8pt)[
          {debtor_name}\
          {debtor_street}\
          {debtor_postal_city}
        ]
        #v(1fr)
        // Bereich Betrag — Receipt amount area (§3.6.3)
        #grid(columns: (auto, 1fr), column-gutter: 3mm,
          [
            #text(size: 6pt, weight: "bold")[{currency_label}]
            #v(1mm)
            #text(size: 8pt)[{currency}]
          ],
          [
            #text(size: 6pt, weight: "bold")[{amount_label}]
            #v(1mm)
            #text(size: 8pt)[{total}]
          ],
        )
        #v(5mm)
        // Bereich Annahmestelle (§3.6.4)
        #align(right)[#text(size: 6pt, weight: "bold")[{acceptance_point_label}]]
      ],
      // ═══ ZAHLTEIL (Payment Part) — 148 × 105mm (§3.5) ═══
      // §3.4: Title 11pt bold, headings 8pt bold, values 10pt
      box(width: 148mm, height: 105mm, inset: (left: 5mm, top: 5mm, right: 5mm, bottom: 5mm))[
        #text(size: 11pt, weight: "bold")[{payment_part_label}]
        #v(5mm)
        #grid(columns: (51mm, 1fr), column-gutter: 5mm,
          // Bereich Swiss QR Code — 46×46mm with 5mm border (§3.5.2, §6.4)
          [#image("qrcode.png", width: 46mm)],
          // Bereich Angaben — Payment info area (§3.5.4)
          [
            #text(size: 8pt, weight: "bold")[{account_payable_to_label}]
            #v(1mm)
            #text(size: 10pt)[
              {iban}\
              {creditor_name}\
              {creditor_street}\
              {creditor_postal} {creditor_city}
            ]
            #v(2mm)
            #text(size: 8pt, weight: "bold")[{reference_label}]
            #v(1mm)
            #text(size: 10pt)[{reference}]
            #v(2mm)
            #text(size: 8pt, weight: "bold")[{additional_info_label}]
            #v(1mm)
            #text(size: 10pt)[{additional_info}]
            #v(2mm)
            #text(size: 8pt, weight: "bold")[{payable_by_label}]
            #v(1mm)
            #text(size: 10pt)[
              {debtor_name}\
              {debtor_street}\
              {debtor_postal_city}
            ]
          ],
        )
        #v(1fr)
        // Bereich Betrag — Payment amount area (§3.5.3)
        #grid(columns: (auto, 1fr), column-gutter: 5mm,
          [
            #text(size: 8pt, weight: "bold")[{currency_label}]
            #v(1mm)
            #text(size: 10pt)[{currency}]
          ],
          [
            #text(size: 8pt, weight: "bold")[{amount_label}]
            #v(1mm)
            #text(size: 10pt)[{total}]
          ],
        )
      ],
    )
  ]
]"##,
        receipt_label = labels.receipt,
        payment_part_label = labels.payment_part,
        account_payable_to_label = labels.account_payable_to,
        reference_label = labels.reference,
        additional_info_label = labels.additional_info,
        payable_by_label = labels.payable_by,
        currency_label = labels.currency,
        amount_label = labels.amount,
        acceptance_point_label = labels.acceptance_point,
        iban = text(&iban(&data.iban)),
        creditor_name = text(&creditor.name),
        creditor_street = text(&creditor.street),
        creditor_postal = text(&creditor.postal_code),
        creditor_city = text(&creditor.city),
        reference = text(&reference.display),
        additional_info = text(data.number),
        debtor_name = text(&debtor.name),
        debtor_street = text(&debtor.street),
        debtor_postal_city = text(&debtor_postal_city),
        currency = data.currency,
        total = money_qr(data.total),
    )
}
