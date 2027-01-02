//! Building blocks of the invoice and credit note PDFs.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{company_setting, contact, currency, vat_rate};
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, EntityTrait};

use super::chart_service::ChartKind;
use super::country;
use super::einvoice::zugferd;
use super::exchange_rate_service::ExchangeRateService;
use super::german_invoice;

/// Text as a Typst string, so that no character in it is taken as markup.
pub(super) fn text(s: &str) -> String {
    format!("#\"{}\";", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn date(d: NaiveDate) -> String {
    d.format("%d.%m.%Y").to_string()
}

/// How a document writes its numbers. A German company writes 1.234,56.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Numbers {
    Swiss,
    German,
}

impl Numbers {
    pub(super) fn of(company: &company_setting::Model) -> Self {
        let german = ChartKind::parse(&company.chart).is_some_and(ChartKind::is_german);
        if german { Self::German } else { Self::Swiss }
    }

    pub(super) fn money(self, d: Decimal) -> String {
        match self {
            Self::Swiss => grouped(d, '\u{2019}', '.'),
            Self::German => grouped(d, '.', ','),
        }
    }

    pub(super) fn number(self, d: Decimal) -> String {
        let text = d.normalize().to_string();
        if self == Self::German { text.replace('.', ",") } else { text }
    }
}

/// An amount as this company writes it, for texts outside the PDFs.
pub fn company_money(company: &company_setting::Model, d: Decimal) -> String {
    Numbers::of(company).money(d)
}

/// QR bills use a space between thousands (IG QR-bill §3.5.3).
pub(super) fn money_qr(d: Decimal) -> String {
    grouped(d, ' ', '.')
}

fn grouped(d: Decimal, separator: char, decimal: char) -> String {
    let s = format!("{:.2}", super::sales_booking::round(d).abs());
    let (whole, cents) = s.split_once('.').unwrap_or((&s, "00"));
    let mut out = String::from(if d.is_sign_negative() && !d.is_zero() { "-" } else { "" });
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(separator);
        }
        out.push(c);
    }
    format!("{out}{decimal}{cents}")
}

pub(super) fn iban(iban: &str) -> String {
    let chars: Vec<char> = iban.chars().filter(|c| !c.is_whitespace()).collect();
    chars.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// The recipient's address, one line each. The country is only named abroad.
pub(super) fn address(c: &contact::Model, company: &company_setting::Model, language: &str) -> String {
    let some = |v: &Option<String>| v.as_deref().unwrap_or_default().trim().to_string();
    let abroad = c.country.as_deref().filter(|v| {
        !v.trim().is_empty() && country::code(v) != country::code(&company.country)
    });
    let lines = [
        c.name1.trim().to_string(),
        some(&c.name2),
        some(&c.address),
        format!("{} {}", some(&c.postal_code), some(&c.city)).trim().to_string(),
        abroad.map(|v| country::name(v, language)).unwrap_or_default(),
    ];
    let lines: Vec<String> = lines.iter().filter(|l| !l.is_empty()).map(|l| text(l)).collect();
    lines.join(" \\\n")
}

/// Label and value pairs in two columns, without the empty ones.
pub(super) fn details(rows: &[(&str, String)]) -> String {
    let cells: String = rows
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(label, value)| format!("[{label}:], [*{}*], ", text(value)))
        .collect();
    format!("#grid(columns: (auto, auto), column-gutter: 8pt, row-gutter: 5pt, {cells})")
}

/// Label and value pairs of the page footer, without the empty ones.
pub(super) fn footer(company: &company_setting::Model, rows: &[(&str, String)]) -> String {
    let own = format!("{}, {} {}", company.street, company.postal_code, company.city);
    let mut parts = vec![format!("*{}* {}", text(&company.legal_name), text(&own))];
    for (label, value) in rows.iter().filter(|(_, value)| !value.trim().is_empty()) {
        parts.push(format!("*{label}:* {}", text(value)));
    }
    let mut footer = parts.join(" #h(6pt) ");
    if let Some(line) = german_invoice::register_line(company) {
        footer.push_str(&format!(" \\ {}", text(&line)));
    }
    footer
}

pub(super) fn logo_block(company: &company_setting::Model, has_logo: bool) -> String {
    if has_logo {
        return r#"#image("logo.png", width: 40mm, height: 25mm, fit: "contain")"#.to_string();
    }
    let name = company.trade_name.as_deref().unwrap_or(&company.legal_name);
    format!(r#"#text(size: 18pt, weight: "bold")[{}]"#, text(name))
}

/// The document's currency; without one it is the ledger currency.
pub async fn currency_of(
    db: &DatabaseConnection,
    id: Option<&str>,
) -> Result<currency::Model, AppError> {
    let found = match id {
        Some(id) => currency::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?,
        None => None,
    };
    match found {
        Some(currency) => Ok(currency),
        None => ExchangeRateService::base_currency(db).await,
    }
}

/// Rate in percent by the id of the VAT code.
pub(super) type Rates = HashMap<String, Decimal>;

pub(super) async fn vat_rates(db: &DatabaseConnection) -> Result<Rates, AppError> {
    let all = vat_rate::Entity::find().all(db).await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(all.into_iter().map(|v| (v.id, v.rate)).collect())
}

pub(super) fn percent(numbers: Numbers, rates: &Rates, vat_rate_id: Option<&str>) -> String {
    let rate = vat_rate_id.and_then(|id| rates.get(id)).copied().unwrap_or_default();
    format!("{}%", numbers.number(rate))
}

/// Words around the totals of a document.
pub(super) struct TotalLabels {
    pub subtotal: &'static str,
    pub plus: &'static str,
    pub vat: &'static str,
    pub on: &'static str,
    pub total: &'static str,
}

/// Net, VAT per rate (the law asks for each one) and the amount to pay.
/// `lines` holds the VAT code, net amount and VAT of each line.
pub(super) fn totals(
    numbers: Numbers,
    labels: &TotalLabels,
    currency: &str,
    rates: &Rates,
    lines: &[(Option<&str>, Decimal, Decimal)],
    total: Decimal,
) -> String {
    let mut by_rate: BTreeMap<Decimal, (Decimal, Decimal)> = BTreeMap::new();
    for (id, net, vat) in lines {
        let rate = id.and_then(|id| rates.get(id)).copied().unwrap_or_default();
        let sums = by_rate.entry(rate).or_default();
        sums.0 += net;
        sums.1 += vat;
    }
    let net: Decimal = lines.iter().map(|l| l.1).sum();
    let several = by_rate.len() > 1;
    let mut rows = String::new();
    for (rate, (base, vat)) in by_rate.iter().rev().filter(|(rate, _)| !rate.is_zero()) {
        let on = if several { format!(" {} {}", labels.on, numbers.money(*base)) } else { String::new() };
        let label = format!("{} {}% {}{on}", labels.plus, numbers.number(*rate), labels.vat);
        rows.push_str(&format!("[{}], [{}],\n", text(&label), numbers.money(*vat)));
    }
    if !rows.is_empty() {
        rows = format!("[*{}*], [*{}*],\n{rows}", labels.subtotal, numbers.money(net));
        rows = format!(
            "#grid(columns: (auto, 80pt), column-gutter: 10pt, row-gutter: 6pt, align: right, {rows})\n\
             #v(1mm)\n#line(length: 200pt, stroke: 0.6pt)\n#v(1mm)\n"
        );
    }
    format!(
        "#align(right)[\n{rows}#text(size: 11pt, weight: \"bold\")[{}: {} {}]\n]",
        labels.total, text(currency), numbers.money(total)
    )
}

/// Page setup and header down to the details below the title.
pub(super) fn head(logo: &str, address: &str, title: &str, left: &str, right: &str) -> String {
    format!(
        r##"#set page(paper: "a4", margin: 20mm)
#set text(size: 9pt, font: ("Noto Sans", "Helvetica", "Arial", "Liberation Sans"))
#align(right)[{logo}]
#v(12mm)
{address}
#v(10mm)
#text(size: 14pt, weight: "bold")[{title}]
#v(3mm)
#text(size: 8pt)[#grid(columns: (1fr, auto), [{left}], [{right}])]
#v(6mm)
"##
    )
}

fn compile(source: &str, files: Vec<(&str, Vec<u8>)>) -> Result<typst::layout::PagedDocument, AppError> {
    use typst_as_lib::typst_kit_options::TypstKitFontOptions;
    use typst_as_lib::TypstEngine;

    let files: Vec<(&str, &[u8])> = files.iter().map(|(name, data)| (*name, data.as_slice())).collect();
    let fonts = TypstKitFontOptions::new().include_system_fonts(true).include_embedded_fonts(true);
    let engine = TypstEngine::builder()
        .main_file(source)
        .search_fonts_with(fonts)
        .with_static_file_resolver(files)
        .build();
    engine
        .compile()
        .output
        .map_err(|e| AppError::Internal(format!("Typst compile error: {e}")))
}

/// A ZUGFeRD PDF: the XML attached to a PDF/A-3. `date` is the document's.
pub(super) fn render_zugferd(
    source: &str,
    mut files: Vec<(&str, Vec<u8>)>,
    xml: String,
    date: NaiveDate,
) -> Result<Vec<u8>, AppError> {
    let failed = |e: String| AppError::Internal(format!("PDF generation failed: {e}"));
    let day = format!(
        "#set document(date: datetime(year: {}, month: {}, day: {}))\n",
        date.year(), date.month(), date.day()
    );
    files.push((zugferd::FILE, xml.into_bytes()));
    let doc = compile(&format!("{day}{source}{}", zugferd::attach()), files)?;
    let options = typst_pdf::PdfOptions {
        standards: typst_pdf::PdfStandards::new(&[typst_pdf::PdfStandard::A_3b]).map_err(|e| failed(e.to_string()))?,
        ..Default::default()
    };
    let pdf = typst_pdf::pdf(&doc, &options).map_err(|e| failed(format!("{e:?}")))?;
    zugferd::add_metadata(&pdf)
}

pub(super) fn render(source: &str, files: Vec<(&str, Vec<u8>)>) -> Result<Vec<u8>, AppError> {
    let doc = compile(source, files)?;
    typst_pdf::pdf(&doc, &Default::default())
        .map_err(|e| AppError::Internal(format!("PDF generation failed: {e:?}")))
}

/// The first pages of any PDF as PNG pictures.
pub fn pdf_pictures(pdf: &[u8], first: usize) -> Result<Vec<Vec<u8>>, AppError> {
    let mut all = Vec::new();
    for page in 1..=first {
        let source = format!(
            "#set page(width: auto, height: auto, margin: 0pt)\n#image(\"file.pdf\", page: {page})"
        );
        match pictures(&source, vec![("file.pdf", pdf.to_vec())], 1) {
            Ok((one, _)) => all.extend(one),
            // There is no such page any more.
            Err(_) if page > 1 => break,
            Err(e) => return Err(e),
        }
    }
    Ok(all)
}

/// The first pages as PNG pictures, and how many pages there are.
pub(super) fn pictures(
    source: &str,
    files: Vec<(&str, Vec<u8>)>,
    first: usize,
) -> Result<(Vec<Vec<u8>>, usize), AppError> {
    // An A4 page becomes 893 x 1263 pixels: easy to read and small.
    const PIXELS_PER_POINT: f64 = 1.5;
    // The page size comes from the file, so a huge one must not fill the memory.
    const LONGEST_SIDE: f64 = 2500.0;
    let doc = compile(source, files)?;
    let pages = doc.pages.iter().take(first).map(|page| {
        let size = page.frame.size();
        let scale = PIXELS_PER_POINT.min(LONGEST_SIDE / size.x.to_pt().max(size.y.to_pt()));
        typst_render::render(page, scale as f32)
            .encode_png()
            .map_err(|e| AppError::Internal(format!("Preview failed: {e}")))
    });
    Ok((pages.collect::<Result<_, _>>()?, doc.pages.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_page_becomes_a_small_picture() {
        let pdf = render("#set page(width: 14000pt, height: 9000pt)\nMade up", vec![]).unwrap();
        let picture = &pdf_pictures(&pdf, 1).unwrap()[0];
        let side = |at: usize| u32::from_be_bytes(picture[at..at + 4].try_into().unwrap());
        assert!(side(16) <= 2501 && side(20) <= 2501, "{} x {}", side(16), side(20));
    }
}
