use konto_common::error::AppError;
use konto_common::markdown::md_to_typst;
use konto_db::entities::{bank_account, company_setting, contact, invoice, invoice_line, vat_rate};
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::contact_repo::ContactRepo;
use konto_db::repository::invoice_repo::InvoiceRepo;
use konto_db::repository::settings_repo::SettingsRepo;
use sea_orm::{DatabaseConnection, DbErr};

use super::chart_service::ChartKind;
use super::german_invoice;
use super::language::normalize_or_default;
use super::einvoice::{issue, Profile};
use super::pdf_common::*;
use super::pdf_invoice_girocode::GiroCode;
use super::pdf_invoice_labels::{invoice_labels, InvoiceLabels};
use super::pdf_invoice_qr::QrBill;
use super::vat_resolution_service::VatResolutionService;

pub struct PdfInvoiceService;

impl PdfInvoiceService {
    pub async fn generate(db: &DatabaseConnection, invoice_id: &str) -> Result<Vec<u8>, AppError> {
        let data = fetch_data(db, invoice_id).await?;
        let (source, files) = build(&data)?;
        // German invoices carry the e-invoice, where the data suffices for one.
        if let Ok(xml) = issue::invoice_xml(db, invoice_id, Profile::Zugferd).await {
            return render_zugferd(&source, files, xml, data.invoice.issue_date);
        }
        render(&source, files)
    }

    /// The first pages as PNG pictures, and how many pages there are.
    pub async fn preview(
        db: &DatabaseConnection,
        invoice_id: &str,
        pages: usize,
    ) -> Result<(Vec<Vec<u8>>, usize), AppError> {
        let data = fetch_data(db, invoice_id).await?;
        let (source, files) = build(&data)?;
        pictures(&source, files, pages)
    }
}

struct PdfData {
    invoice: invoice::Model,
    lines: Vec<invoice_line::Model>,
    contact: contact::Model,
    company: company_setting::Model,
    bank: Option<bank_account::Model>,
    currency: String,
    rates: Rates,
    contact_person: Option<String>,
    /// The rate of each line
    line_rates: Vec<Option<vat_rate::Model>>,
}

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

async fn fetch_data(db: &DatabaseConnection, id: &str) -> Result<PdfData, AppError> {
    let invoice = InvoiceRepo::find_by_id(db, id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Invoice not found".into()))?;
    let lines = InvoiceRepo::find_lines_by_invoice(db, id).await.map_err(database)?;
    let contact = ContactRepo::find_by_id(db, &invoice.contact_id)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    let company = SettingsRepo::find(db)
        .await
        .map_err(database)?
        .ok_or_else(|| AppError::NotFound("Company settings not configured".into()))?;
    let currency = currency_of(db, invoice.currency_id.as_deref()).await?;
    // The account chosen on the invoice, else the one for its currency.
    let bank_id = invoice.bank_account_id.as_ref().or(currency.default_bank_account_id.as_ref());
    let bank = match bank_id {
        Some(id) => BankAccountRepo::find_by_id(db, id).await.map_err(database)?,
        None => BankAccountRepo::find_default(db).await.map_err(database)?,
    };
    let contact_person = match &invoice.contact_person_id {
        Some(id) => ContactRepo::find_by_id(db, id).await.map_err(database)?.map(|p| {
            format!("{} {}", p.name2.unwrap_or_default(), p.name1).trim().to_string()
        }),
        None => None,
    };
    let rates = vat_rates(db).await?;
    let line_rates = german_invoice::line_rates(db, &lines).await?;
    Ok(PdfData { line_rates, invoice, lines, contact, company, bank, currency: currency.code, rates, contact_person })
}

type Files = Vec<(&'static str, Vec<u8>)>;

fn build(data: &PdfData) -> Result<(String, Files), AppError> {
    let numbers = Numbers::of(&data.company);
    let (s, c, inv) = (&data.company, &data.contact, &data.invoice);
    let number = inv.invoice_number.as_deref().unwrap_or("DRAFT");
    let language =
        normalize_or_default(inv.language.as_deref().or(c.language.as_deref()), &s.ui_language);
    let german = ChartKind::parse(&s.chart).is_some_and(ChartKind::is_german);
    let mut labels = invoice_labels(&language);
    if german {
        labels.use_german_law(&language);
    }
    let some = |v: &Option<String>| v.clone().unwrap_or_default();

    let mut files = Files::new();
    let logo = super::logo::load(s.logo_url.as_deref());
    let logo_markup = logo_block(s, logo.is_some());
    files.extend(logo.map(|l| ("logo.png", l)));

    let customer_number = c
        .customer_number
        .clone()
        .or_else(|| c.bexio_id.map(|id| format!("{id:06}")))
        .unwrap_or_default();
    let period = match (inv.service_date, inv.service_date_end) {
        (Some(from), Some(to)) => format!("{} – {}", date(from), date(to)),
        (from, _) => from.map(date).unwrap_or_default(),
    };
    let left = details(&[
        (labels.date, date(inv.issue_date)),
        (labels.delivery_date, if german { period } else { String::new() }),
        (labels.due_date, date(inv.due_date)),
        (labels.tax_number, if german { some(&s.tax_number) } else { String::new() }),
        (labels.vat_number, some(&s.vat_number)),
    ]);
    let right = details(&[
        (labels.contact_person, some(&data.contact_person)),
        (labels.customer_number, customer_number),
        (labels.customer_vat_number, some(&c.vat_number)),
    ]);
    let title = format!("{} {}", labels.invoice_title, text(number));
    let head = head(&logo_markup, &address(c, s, &language), &title, &left, &right);

    let vat_lines: Vec<_> = data
        .lines
        .iter()
        .map(|l| (l.vat_rate_id.as_deref(), l.line_total, l.vat_amount))
        .collect();
    let bank = data.bank.as_ref();
    let footer = footer(s, &[
        (labels.email, some(&s.email)),
        (labels.bank, bank.map(|b| b.bank_name.clone()).unwrap_or_default()),
        (labels.iban, bank.map(|b| iban(&b.iban)).unwrap_or_default()),
        (labels.vat_number, some(&s.vat_number)),
        (labels.website, some(&s.website)),
    ]);
    let is_draft = inv.invoice_number.is_none();
    let swiss = QrBill::new((number, is_draft), &data.currency, inv.total, s, c, bank);
    let giro = GiroCode::new(number, &data.currency, inv.total, s, bank);
    // Where both are possible, the company's choice decides.
    let prefer_giro = s.eur_payment_code == "girocode";
    let (mut girocode, mut qr) = (String::new(), String::new());
    match (swiss, giro) {
        (Some(bill), giro) if !(prefer_giro && giro.is_some()) => {
            let (section, images) = bill.build(&labels)?;
            files.extend(images);
            qr = section;
        }
        (_, Some(code)) => {
            let (section, images) = code.build(&language)?;
            files.extend(images);
            girocode = section;
        }
        _ => {}
    }

    let mark = if inv.status == "draft" { draft_mark(&language) } else { String::new() };
    let source = format!(
        r##"{mark}{head}
{intro}{table}
#v(4mm)
{totals}
{vat_notice}{closing}{girocode}
#v(1fr)
#line(length: 100%, stroke: 0.3pt + gray)
#v(2mm)
#text(size: 7pt, fill: gray)[{footer}]
{qr}"##,
        intro = paragraph(inv.header_text.as_deref()),
        table = line_table(data, &labels),
        totals = totals(numbers, &labels.totals, &data.currency, &data.rates, &vat_lines, inv.total),
        vat_notice = if german {
            german_invoice::notices(s, &data.line_rates, &language).iter().map(|n| notice(n)).collect()
        } else if inv.vat_amount.is_zero() {
            vat_notice(c, &language, s)
        } else {
            String::new()
        },
        closing = paragraph(inv.footer_text.as_deref()),
    );
    Ok((source, files))
}

/// A draft must not be mistaken for the invoice.
fn draft_mark(language: &str) -> String {
    let word = match language.get(..2).unwrap_or("en") {
        "de" => "ENTWURF",
        "fr" => "BROUILLON",
        "it" => "BOZZA",
        _ => "DRAFT",
    };
    format!("#set page(background: rotate(-45deg, text(90pt, fill: rgb(\"#00000022\"))[{word}]))\n")
}

fn paragraph(markdown: Option<&str>) -> String {
    match markdown {
        Some(t) if !t.trim().is_empty() => format!("{}\n#v(4mm)\n", md_to_typst(t)),
        _ => String::new(),
    }
}

fn line_table(data: &PdfData, labels: &InvoiceLabels) -> String {
    let discount = |l: &invoice_line::Model| l.discount_percent.filter(|d| !d.is_zero());
    let has_discount = data.lines.iter().any(|l| discount(l).is_some());
    let mut rows = String::new();
    for l in &data.lines {
    let numbers = Numbers::of(&data.company);
        let reduced = match discount(l) {
            _ if !has_discount => String::new(),
            Some(d) => format!("[{}%], ", numbers.number(d)),
            None => "[], ".to_string(),
        };
        rows.push_str(&format!(
            "[{}], [{}], [{}], [{}], {reduced}[{}], [{}],\n",
            l.position,
            md_to_typst(&l.description),
            numbers.number(l.quantity),
            numbers.money(l.unit_price),
            percent(numbers, &data.rates, l.vat_rate_id.as_deref()),
            numbers.money(l.line_total),
        ));
    }
    let (discount_column, discount_align, discount_header) = if has_discount {
        ("auto, ", "right, ", format!("[*{}*], ", labels.discount_header))
    } else {
        ("", "", String::new())
    };
    format!(
        "#table(columns: (28pt, 1fr, auto, auto, {discount_column}auto, auto), \
         align: (left, left, right, right, {discount_align}right, right), \
         stroke: none, inset: (x: 4pt, y: 5pt),\n\
         table.header(table.hline(stroke: 0.6pt), [*{}*], [*{}*], [*{}*], [*{}*], {discount_header}\
         [*{}*], [*{} {}*], table.hline(stroke: 0.4pt)),\n{rows}table.hline(stroke: 0.4pt))",
        labels.position_header, labels.description_header, labels.quantity_header,
        labels.unit_price_header, labels.vat_header, labels.total_header, text(&data.currency),
    )
}

fn notice(sentence: &str) -> String {
    format!("\n#v(3mm)\n#text(size: 8pt, style: \"italic\")[{}]\n", text(sentence))
}

/// Why no VAT is charged, for customers abroad.
fn vat_notice(contact: &contact::Model, language: &str, company: &company_setting::Model) -> String {
    let chart = ChartKind::parse(&company.chart).unwrap_or(ChartKind::Swiss);
    match VatResolutionService::resolve_vat_mode(contact, chart).as_str() {
        "reverse_charge" => {
            let notice = match language {
                "de" => "Reverse Charge — Die Steuerschuld geht auf den Leistungsempfänger über.",
                "fr" => "Autoliquidation — La TVA est due par le destinataire.",
                "it" => "Inversione contabile — L'obbligo IVA è trasferito al destinatario.",
                _ => "Reverse charge — VAT liability transferred to recipient.",
            };
            self::notice(notice)
        }
        "export_exempt" => {
            let notice = match language {
                "de" => "Steuerbefreite Ausfuhrlieferung — Keine MWST erhoben.",
                "fr" => "Exportation exonérée — Pas de TVA appliquée.",
                "it" => "Esportazione esente — Nessuna IVA applicata.",
                _ => "Export exempt — No VAT applied.",
            };
            self::notice(notice)
        }
        _ => String::new(),
    }
}
