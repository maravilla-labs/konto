use konto_common::error::AppError;
use konto_common::markdown::md_to_typst;
use konto_db::entities::{company_setting, contact, credit_note, credit_note_line};
use konto_db::repository::contact_repo::ContactRepo;
use konto_db::repository::credit_note_repo::CreditNoteRepo;
use konto_db::repository::invoice_repo::InvoiceRepo;
use konto_db::repository::settings_repo::SettingsRepo;
use sea_orm::{DatabaseConnection, DbErr};

use super::chart_service::ChartKind;
use super::language::normalize_or_default;
use super::einvoice::{issue, Profile};
use super::pdf_common::*;

pub struct PdfCreditNoteService;

impl PdfCreditNoteService {
    pub async fn generate(db: &DatabaseConnection, id: &str) -> Result<Vec<u8>, AppError> {
        let data = fetch_data(db, id).await?;
        let logo = super::logo::load(data.company.logo_url.as_deref());
        let source = source(&data, logo.is_some());
        let files: Vec<_> = logo.map(|l| ("logo.png", l)).into_iter().collect();
        if let Ok(xml) = issue::credit_note_xml(db, id, Profile::Zugferd).await {
            return render_zugferd(&source, files, xml, data.credit_note.issue_date);
        }
        render(&source, files)
    }
}

struct PdfData {
    credit_note: credit_note::Model,
    lines: Vec<credit_note_line::Model>,
    contact: contact::Model,
    company: company_setting::Model,
    language: String,
    currency: String,
    rates: Rates,
    invoice_number: Option<String>,
}

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

async fn fetch_data(db: &DatabaseConnection, id: &str) -> Result<PdfData, AppError> {
    let credit_note = CreditNoteRepo::find_by_id(db, id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Credit note not found".into()))?;
    let lines = CreditNoteRepo::find_lines_by_credit_note(db, id).await.map_err(database)?;
    let contact = ContactRepo::find_by_id(db, &credit_note.contact_id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    let company = SettingsRepo::find(db)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Company settings not configured".into()))?;
    let invoice = match &credit_note.invoice_id {
        Some(id) => InvoiceRepo::find_by_id(db, id).await.map_err(database)?,
        None => None,
    };
    let language = normalize_or_default(
        invoice.as_ref().and_then(|i| i.language.as_deref()).or(contact.language.as_deref()),
        &company.ui_language,
    );
    let currency = currency_of(db, credit_note.currency_id.as_deref()).await?.code;
    let rates = vat_rates(db).await?;
    let invoice_number = invoice.and_then(|i| i.invoice_number);
    Ok(PdfData { credit_note, lines, contact, company, language, currency, rates, invoice_number })
}

fn source(data: &PdfData, has_logo: bool) -> String {
    let (s, cn) = (&data.company, &data.credit_note);
    let numbers = Numbers::of(s);
    let mut labels = credit_note_labels(&data.language);
    let german = ChartKind::parse(&s.chart).is_some_and(ChartKind::is_german);
    if german && data.language == "de" {
        // In German VAT law a "Gutschrift" is an invoice the customer writes.
        labels.credit_note_title = "Rechnungskorrektur";
    }
    let some = |v: &Option<String>| v.clone().unwrap_or_default();
    let left = details(&[
        (labels.date, date(cn.issue_date)),
        (if german { "Steuernummer" } else { "" }, if german { some(&s.tax_number) } else { String::new() }),
        (labels.vat_number, some(&s.vat_number)),
    ]);
    let right = details(&[(labels.invoice, some(&data.invoice_number))]);
    let number_text = text(cn.credit_note_number.as_deref().unwrap_or("DRAFT"));
    let title = format!("{} {number_text}", labels.credit_note_title);
    let address = address(&data.contact, s, &data.language);
    let head = head(&logo_block(s, has_logo), &address, &title, &left, &right);

    let mut rows = String::new();
    for l in &data.lines {
        rows.push_str(&format!(
            "[{}], [{}], [{}], [{}], [{}], [{}],\n",
            l.sort_order,
            md_to_typst(&l.description),
            numbers.number(l.quantity),
            numbers.money(l.unit_price),
            percent(numbers, &data.rates, l.vat_rate_id.as_deref()),
            numbers.money(l.line_total),
        ));
    }
    let vat_lines: Vec<_> = data
        .lines
        .iter()
        .map(|l| (l.vat_rate_id.as_deref(), l.line_total, l.vat_amount))
        .collect();
    format!(
        r##"{head}
#table(columns: (28pt, 1fr, auto, auto, auto, auto),
  align: (left, left, right, right, right, right),
  stroke: none, inset: (x: 4pt, y: 5pt),
  table.header(table.hline(stroke: 0.6pt), [*{pos}*], [*{desc}*], [*{qty}*], [*{price}*],
    [*{vat}*], [*{total} {currency}*], table.hline(stroke: 0.4pt)),
{rows}table.hline(stroke: 0.4pt))
#v(4mm)
{totals}
#v(1fr)
#line(length: 100%, stroke: 0.3pt + gray)
#v(2mm)
#text(size: 7pt, fill: gray)[{footer}]"##,
        pos = labels.position_header,
        desc = labels.description_header,
        qty = labels.quantity_header,
        price = labels.unit_price_header,
        vat = labels.vat_header,
        total = labels.total_header,
        currency = text(&data.currency),
        totals = totals(numbers, &labels.totals, &data.currency, &data.rates, &vat_lines, cn.total),
        footer = footer(s, &[
            (labels.email, some(&s.email)),
            (labels.vat_number, some(&s.vat_number)),
        ]),
    )
}

struct CreditNoteLabels {
    credit_note_title: &'static str,
    date: &'static str,
    vat_number: &'static str,
    invoice: &'static str,
    totals: TotalLabels,
    position_header: &'static str,
    description_header: &'static str,
    quantity_header: &'static str,
    unit_price_header: &'static str,
    vat_header: &'static str,
    total_header: &'static str,
    email: &'static str,
}

fn credit_note_labels(language: &str) -> CreditNoteLabels {
    match language {
        "de" => CreditNoteLabels {
            credit_note_title: "Gutschrift",
            date: "Datum",
            vat_number: "MWST-Nummer",
            invoice: "Zu Rechnung",
            totals: TotalLabels { subtotal: "Zwischentotal", plus: "zzgl.", vat: "MWST", on: "auf", total: "Total" },
            position_header: "Pos.",
            description_header: "Beschreibung",
            quantity_header: "Menge",
            unit_price_header: "Einzelpreis",
            vat_header: "MWST",
            total_header: "Total",
            email: "E-Mail",
        },
        "fr" => CreditNoteLabels {
            credit_note_title: "Note de crédit",
            date: "Date",
            vat_number: "Numéro TVA",
            invoice: "Pour la facture",
            totals: TotalLabels { subtotal: "Sous-total", plus: "plus", vat: "TVA", on: "sur", total: "Total" },
            position_header: "Pos.",
            description_header: "Description",
            quantity_header: "Quantité",
            unit_price_header: "Prix unitaire",
            vat_header: "TVA",
            total_header: "Total",
            email: "E-mail",
        },
        "it" => CreditNoteLabels {
            credit_note_title: "Nota di credito",
            date: "Data",
            vat_number: "Numero IVA",
            invoice: "Per la fattura",
            totals: TotalLabels { subtotal: "Totale parziale", plus: "più", vat: "IVA", on: "su", total: "Totale" },
            position_header: "Pos.",
            description_header: "Descrizione",
            quantity_header: "Quantità",
            unit_price_header: "Prezzo unitario",
            vat_header: "IVA",
            total_header: "Totale",
            email: "E-mail",
        },
        _ => CreditNoteLabels {
            credit_note_title: "Credit Note",
            date: "Date",
            vat_number: "VAT Number",
            invoice: "For invoice",
            totals: TotalLabels { subtotal: "Subtotal", plus: "plus", vat: "VAT", on: "on", total: "Total" },
            position_header: "Pos.",
            description_header: "Description",
            quantity_header: "Quantity",
            unit_price_header: "Unit Price",
            vat_header: "VAT",
            total_header: "Total",
            email: "E-mail",
        },
    }
}
