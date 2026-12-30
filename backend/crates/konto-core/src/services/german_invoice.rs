//! What an invoice of a German company has to say before it is issued and on
//! paper: §§ 14 and 14a UStG, §§ 33 and 34a UStDV (gesetze-im-internet.de,
//! read 30 December 2026), and § 35a GmbHG. Books with the Swiss chart are not concerned.

use chrono::NaiveDate;
use konto_common::enums::InvoiceStatus;
use konto_common::error::AppError;
use konto_db::entities::{company_setting, contact, invoice, invoice_line, vat_rate};
use rust_decimal::Decimal;
use sea_orm::{ActiveModelTrait, DatabaseConnection, DbErr, EntityTrait, Set};

use super::chart_service::ChartKind;
use super::invoice_service::InvoiceService;

/// Categories whose invoices have to name both VAT IDs.
const CROSS_BORDER: [&str; 2] = ["zero_reverse_charge", "zero_eu_supply"];

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

fn blank(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim().is_empty())
}

/// An end needs a start and does not come before it.
pub fn check_period(from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<(), AppError> {
    match (from, to) {
        (None, Some(_)) => Err(AppError::Validation("The delivery period needs a start".into())),
        (Some(from), Some(to)) if to < from => {
            Err(AppError::Validation("The delivery period ends before it starts".into()))
        }
        _ => Ok(()),
    }
}

/// When the goods were delivered or the work was done. Only drafts change.
pub async fn set_service_period(
    db: &DatabaseConnection,
    id: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<invoice::Model, AppError> {
    check_period(from, to)?;
    let inv = InvoiceService::get_invoice_model(db, id).await?;
    if inv.status != InvoiceStatus::Draft.as_str() {
        return Err(AppError::Validation("Only draft invoices can be changed".into()));
    }
    let mut model: invoice::ActiveModel = inv.into();
    model.service_date = Set(from);
    model.service_date_end = Set(to);
    model.update(db).await.map_err(db_err)
}

/// The rates of the lines; `None` for a line without one.
pub(super) async fn line_rates(
    db: &DatabaseConnection,
    lines: &[invoice_line::Model],
) -> Result<Vec<Option<vat_rate::Model>>, AppError> {
    let all = vat_rate::Entity::find().all(db).await.map_err(db_err)?;
    let of = |id: &Option<String>| all.iter().find(|r| Some(&r.id) == id.as_ref()).cloned();
    Ok(lines.iter().map(|l| of(&l.vat_rate_id)).collect())
}

/// Refuses to issue an invoice of a German company that lacks what the law asks
/// for. The message names every gap with a key the screens translate.
pub(super) async fn check_before_issue(
    db: &DatabaseConnection,
    inv: &invoice::Model,
    lines: &[invoice_line::Model],
) -> Result<(), AppError> {
    if !ChartKind::of(db).await?.is_german() {
        return Ok(());
    }
    let company = company_setting::Entity::find().one(db).await.map_err(db_err)?;
    let company = company.ok_or_else(|| AppError::NotFound("Company settings not configured".into()))?;
    let customer = contact::Entity::find_by_id(&inv.contact_id).one(db).await.map_err(db_err)?;
    let customer = customer.ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    let gaps = gaps(inv, &company, &customer, &line_rates(db, lines).await?);
    if gaps.is_empty() {
        return Ok(());
    }
    let list: Vec<_> = gaps.iter().map(|(key, text)| format!("[{key}] {text}")).collect();
    Err(AppError::Refused {
        code: "invoice_incomplete",
        message: format!("This invoice cannot be issued yet. {}", list.join("; ")),
    })
}

fn gaps(
    inv: &invoice::Model,
    company: &company_setting::Model,
    customer: &contact::Model,
    rates: &[Option<vat_rate::Model>],
) -> Vec<(&'static str, &'static str)> {
    let category = |c: &str| rates.iter().flatten().any(|r| r.vat_category == c);
    let cross_border = CROSS_BORDER.iter().any(|c| category(c));
    // Invoices up to EUR 250 need less, unless the customer owes the tax or
    // the goods go to another EU country (§ 33 UStDV).
    let small = inv.total.abs() <= Decimal::from(250)
        && !cross_border
        && !category("zero_reverse_charge_domestic");

    let mut gaps = Vec::new();
    let mut need = |missing: bool, key, text| {
        if missing {
            gaps.push((key, text));
        }
    };
    let address = [&company.legal_name, &company.street, &company.postal_code, &company.city];
    need(address.iter().any(|v| v.trim().is_empty()), "company_address",
        "your company's name and address are incomplete");
    need(has_register(company) && register_line(company).is_none(), "company_register",
        "the register court, register number and managing directors are missing (company settings)");
    need(!small && blank(company.tax_number.as_deref()) && blank(company.vat_number.as_deref()),
        "tax_id", "your tax number or VAT ID is missing (company settings)");
    let customer_address = [&customer.address, &customer.postal_code, &customer.city];
    need(!small && customer_address.iter().any(|v| blank(v.as_deref())), "customer_address",
        "the customer's address is incomplete");
    need(!small && inv.service_date.is_none(), "delivery_date", "the delivery date is missing");
    need(rates.iter().any(Option::is_none), "vat_rate", "every line needs a VAT rate");
    let without_reason = |r: &vat_rate::Model| {
        r.rate.is_zero() && !r.vat_category.starts_with("zero_")
            && !matches!(r.vat_category.as_str(), "exempt" | "small_business")
    };
    need(rates.iter().flatten().any(without_reason), "vat_reason",
        "a line at 0 % needs a rate that says why no VAT is charged");
    need(company.vat_method == "exempt" && !inv.vat_amount.is_zero(), "small_business",
        "as a small business (§ 19 UStG) you cannot charge VAT");
    need(cross_border && blank(company.vat_number.as_deref()), "own_vat_id",
        "your VAT ID is needed for this invoice");
    need(cross_border && blank(customer.vat_number.as_deref()), "customer_vat_id",
        "the customer's VAT ID is needed for this invoice");
    gaps
}

/// GmbH and UG have to name their register entry and managing directors.
fn has_register(company: &company_setting::Model) -> bool {
    company.legal_entity_type.as_deref().is_none_or(|t| t.starts_with("GmbH") || t.starts_with("UG"))
}

/// The statements § 35a GmbHG asks for on business letters, in German as the
/// register is. `None` in Swiss books or while something is missing.
pub(super) fn register_line(company: &company_setting::Model) -> Option<String> {
    let german = ChartKind::parse(&company.chart).is_some_and(ChartKind::is_german);
    if !german || !has_register(company) {
        return None;
    }
    let filled = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let seat = filled(&company.registered_seat).unwrap_or_else(|| company.city.trim().to_string());
    let form = company.legal_entity_type.as_deref().unwrap_or("GmbH");
    let mut line = format!(
        "{form} · Sitz: {seat} · Registergericht: {}, {} · Geschäftsführung: {}",
        filled(&company.register_court)?,
        filled(&company.register_number)?,
        filled(&company.managing_directors)?,
    );
    if let Some(chair) = filled(&company.supervisory_chair) {
        line.push_str(&format!(" · Vorsitz des Aufsichtsrats: {chair}"));
    }
    Some(line)
}

/// The sentences that say why no VAT is charged.
pub(super) fn notices(
    company: &company_setting::Model,
    rates: &[Option<vat_rate::Model>],
    language: &str,
) -> Vec<&'static str> {
    if company.vat_method == "exempt" {
        return vec![match language {
            "de" => "Steuerbefreiung für Kleinunternehmer (§ 19 UStG).",
            "fr" => "Exonération des petites entreprises (§ 19 UStG).",
            "it" => "Esenzione per le piccole imprese (§ 19 UStG).",
            _ => "Exempt as a small business (§ 19 UStG).",
        }];
    }
    let mut notices = Vec::new();
    for rate in rates.iter().flatten().filter(|r| r.rate.is_zero()) {
        let text = match (rate.vat_category.as_str(), language) {
            ("zero_reverse_charge" | "zero_reverse_charge_domestic", "de") => "Steuerschuldnerschaft des Leistungsempfängers.",
            ("zero_reverse_charge" | "zero_reverse_charge_domestic", "fr") => "Autoliquidation.",
            ("zero_reverse_charge" | "zero_reverse_charge_domestic", "it") => "Inversione contabile.",
            ("zero_reverse_charge" | "zero_reverse_charge_domestic", _) => "Reverse charge.",
            ("zero_eu_supply", "de") => "Steuerfreie innergemeinschaftliche Lieferung (§ 4 Nr. 1b, § 6a UStG).",
            ("zero_eu_supply", "fr") => "Livraison intracommunautaire exonérée (§ 4 Nr. 1b, § 6a UStG).",
            ("zero_eu_supply", "it") => "Cessione intracomunitaria esente (§ 4 Nr. 1b, § 6a UStG).",
            ("zero_eu_supply", _) => "Tax-exempt intra-Community supply (§ 4 Nr. 1b, § 6a UStG).",
            ("zero_export", "de") => "Steuerfreie Ausfuhrlieferung (§ 4 Nr. 1a, § 6 UStG).",
            ("zero_export", "fr") => "Exportation exonérée (§ 4 Nr. 1a, § 6 UStG).",
            ("zero_export", "it") => "Esportazione esente (§ 4 Nr. 1a, § 6 UStG).",
            ("zero_export", _) => "Tax-exempt export delivery (§ 4 Nr. 1a, § 6 UStG).",
            ("zero_outside", "de") => "Im Inland nicht steuerbare Leistung (§ 3a UStG).",
            ("zero_outside", "fr") => "Prestation non imposable en Allemagne (§ 3a UStG).",
            ("zero_outside", "it") => "Prestazione non imponibile in Germania (§ 3a UStG).",
            ("zero_outside", _) => "Service not taxable in Germany (§ 3a UStG).",
            ("exempt", "de") => "Umsatzsteuerfreie Leistung.",
            ("exempt", "fr") => "Prestation exonérée de TVA.",
            ("exempt", "it") => "Prestazione esente da IVA.",
            ("exempt", _) => "Exempt from VAT.",
            _ => continue,
        };
        if !notices.contains(&text) {
            notices.push(text);
        }
    }
    notices
}
