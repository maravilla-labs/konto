use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::company_setting;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::Writer;
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::BTreeMap;
use std::io::Cursor;

use super::report_service::ReportService;
use super::report_types::VatReport;
use super::vat_report::{round_centimes, taxed_gross};

const ECH0217_NS: &str = "http://www.ech.ch/xmlns/eCH-0217/2";
const ECH0058_NS: &str = "http://www.ech.ch/xmlns/eCH-0058/5";

type XmlWriter = Writer<Cursor<Vec<u8>>>;

/// Input data for eCH-0217 V2.0.0 XML generation.
pub struct VatDeclarationInput {
    pub from_date: NaiveDate,
    pub to_date: NaiveDate,
    /// 1 = Initial, 2 = Correction, 3 = Annual reconciliation
    pub type_of_submission: i32,
    /// 1 = Agreed (vereinbart), 2 = Received (vereinnahmt)
    pub form_of_reporting: i32,
    pub business_reference_id: Option<String>,
    // Turnover computation (Ziffer 200-280)
    pub total_consideration: Decimal,
    pub supplies_to_foreign: Decimal,
    pub supplies_abroad: Decimal,
    pub transfer_notification: Decimal,
    pub supplies_exempt: Decimal,
    pub reduction_of_consideration: Decimal,
    pub various_deduction: Decimal,
    // Other flows of funds
    pub subsidies: Decimal,
    pub donations: Decimal,
}

pub struct VatXmlService;

impl VatXmlService {
    /// Generate eCH-0217 V2.0.0 XML for MWST declaration.
    pub async fn generate(
        db: &DatabaseConnection,
        input: VatDeclarationInput,
    ) -> Result<Vec<u8>, AppError> {
        let settings = company_setting::Entity::find()
            .one(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::Validation("Company settings not found".into()))?;

        let vat_report = ReportService::vat_report(db, input.from_date, input.to_date).await?;

        let uid = extract_uid(settings.vat_number.as_deref())?;
        let is_flat_rate = settings.vat_method == "flat_rate";

        let total_deduction = input.supplies_to_foreign
            + input.supplies_abroad
            + input.transfer_notification
            + input.supplies_exempt
            + input.reduction_of_consideration
            + input.various_deduction;
        check_turnover(&vat_report, input.total_consideration - total_deduction, is_flat_rate)?;

        // Build XML
        let buf = Cursor::new(Vec::new());
        let mut w = Writer::new_with_indent(buf, b' ', 2);

        // XML declaration
        w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
            .map_err(io_err)?;

        // Root element
        let mut root = BytesStart::new("VATDeclaration");
        root.push_attribute(("xmlns", ECH0217_NS));
        root.push_attribute(("xmlns:eCH-0058", ECH0058_NS));
        w.write_event(Event::Start(root)).map_err(io_err)?;

        write_general_info(&mut w, &uid, &settings.legal_name, &input)?;
        write_turnover_computation(&mut w, &input)?;
        if is_flat_rate {
            write_net_tax_rate_method(&mut w, &vat_report, settings.flat_rate_percentage)?;
        } else {
            write_effective_method(&mut w, &vat_report)?;
        }
        dec(&mut w, "payableTax", vat_report.net_vat_owed)?;

        // otherFlowsOfFunds (optional)
        if input.subsidies != Decimal::ZERO || input.donations != Decimal::ZERO {
            write_other_flows(&mut w, input.subsidies, input.donations)?;
        }

        // Close root
        w.write_event(Event::End(BytesEnd::new("VATDeclaration")))
            .map_err(io_err)?;

        Ok(w.into_inner().into_inner())
    }
}

/// UID as eCH-0108 wants it: `CHE` and nine digits, no separators.
fn extract_uid(vat_number: Option<&str>) -> Result<String, AppError> {
    let digits: String =
        vat_number.unwrap_or_default().chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 9 || digits.starts_with('0') {
        return Err(AppError::Refused {
            code: "vat_number_format",
            message: "The company VAT number must look like CHE-123.456.789 MWST".into(),
        });
    }
    Ok(format!("CHE{digits}"))
}

/// The form's taxable turnover (Ziffer 299) has to match the supplies listed
/// per tax rate, or the declaration contradicts itself.
fn check_turnover(report: &VatReport, declared: Decimal, is_flat_rate: bool) -> Result<(), AppError> {
    let booked = if is_flat_rate {
        taxed_gross(report)
    } else {
        report.output_entries.iter().filter(|e| e.rate > Decimal::ZERO).map(|e| e.taxable_amount).sum()
    };
    if (declared - booked).abs() > Decimal::new(5, 2) {
        return Err(AppError::Refused {
            code: "vat_turnover_differs",
            message: format!(
                "Taxable turnover after deductions is {declared:.2}, but the ledger shows {booked:.2}. \
                 Check the total consideration and the deductions."
            ),
        });
    }
    Ok(())
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::Internal(format!("XML generation error: {e}"))
}

fn start(w: &mut XmlWriter, tag: &str) -> Result<(), AppError> {
    w.write_event(Event::Start(BytesStart::new(tag))).map_err(io_err)
}

fn end(w: &mut XmlWriter, tag: &str) -> Result<(), AppError> {
    w.write_event(Event::End(BytesEnd::new(tag))).map_err(io_err)
}

fn elem(w: &mut XmlWriter, tag: &str, value: &str) -> Result<(), AppError> {
    start(w, tag)?;
    w.write_event(Event::Text(BytesText::new(value))).map_err(io_err)?;
    end(w, tag)
}

/// Children of `sendingApplication` are defined by eCH-0058, not eCH-0217.
fn elem_in(w: &mut XmlWriter, tag: &str, value: &str) -> Result<(), AppError> {
    elem(w, &format!("eCH-0058:{tag}"), value)
}

fn dec(w: &mut XmlWriter, tag: &str, value: Decimal) -> Result<(), AppError> {
    elem(w, tag, &format!("{:.2}", round_centimes(value)))
}

fn write_general_info(
    w: &mut XmlWriter,
    uid: &str,
    org_name: &str,
    input: &VatDeclarationInput,
) -> Result<(), AppError> {
    let (from, till) = (input.from_date.to_string(), input.to_date.to_string());
    let reference = match input.business_reference_id.as_deref().map(str::trim) {
        Some(r) if !r.is_empty() => r.chars().take(50).collect(),
        _ => format!("MWST-{from}-{till}-{}", input.type_of_submission),
    };

    start(w, "generalInformation")?;
    elem(w, "uid", uid)?;
    elem(w, "organisationName", org_name)?;
    elem(w, "generationTime", &Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string())?;
    elem(w, "reportingPeriodFrom", &from)?;
    elem(w, "reportingPeriodTill", &till)?;
    elem(w, "typeOfSubmission", &input.type_of_submission.to_string())?;
    elem(w, "formOfReporting", &input.form_of_reporting.to_string())?;
    elem(w, "businessReferenceId", &reference)?;
    start(w, "sendingApplication")?;
    elem_in(w, "manufacturer", "Maravilla Labs")?;
    elem_in(w, "product", "Maravilla Konto")?;
    // eCH-0058 allows ten characters, so a pre-release suffix is cut off.
    let version = env!("CARGO_PKG_VERSION").split('-').next().unwrap_or("0");
    elem_in(w, "productVersion", version)?;
    end(w, "sendingApplication")?;
    end(w, "generalInformation")
}

fn write_turnover_computation(
    w: &mut XmlWriter,
    input: &VatDeclarationInput,
) -> Result<(), AppError> {
    start(w, "turnoverComputation")?;
    dec(w, "totalConsideration", input.total_consideration)?;
    for (tag, value) in [
        ("suppliesToForeignCountries", input.supplies_to_foreign),
        ("suppliesAbroad", input.supplies_abroad),
        ("transferNotificationProcedure", input.transfer_notification),
        ("suppliesExemptFromTax", input.supplies_exempt),
        ("reductionOfConsideration", input.reduction_of_consideration),
    ] {
        if value != Decimal::ZERO {
            dec(w, tag, value)?;
        }
    }
    if input.various_deduction != Decimal::ZERO {
        start(w, "variousDeduction")?;
        dec(w, "amountVariousDeduction", input.various_deduction)?;
        elem(w, "descriptionVariousDeduction", "Diverses")?;
        end(w, "variousDeduction")?;
    }
    end(w, "turnoverComputation")
}

fn write_rate_line(
    w: &mut XmlWriter,
    tag: &str,
    rate: Decimal,
    turnover: Decimal,
) -> Result<(), AppError> {
    start(w, tag)?;
    dec(w, "taxRate", rate)?;
    dec(w, "turnover", turnover)?;
    end(w, tag)
}

/// Services bought abroad (Bezugsteuer), net, one line per rate.
fn write_acquisition_tax(w: &mut XmlWriter, report: &VatReport) -> Result<(), AppError> {
    let mut per_rate: BTreeMap<Decimal, Decimal> = BTreeMap::new();
    for e in &report.acquisition_entries {
        *per_rate.entry(e.rate).or_default() += e.taxable_amount;
    }
    for (rate, turnover) in per_rate.iter().rev() {
        write_rate_line(w, "acquisitionTax", *rate, *turnover)?;
    }
    Ok(())
}

/// Net tax rate method (Saldosteuersatz), turnover including VAT.
fn write_net_tax_rate_method(
    w: &mut XmlWriter,
    report: &VatReport,
    rate: Option<Decimal>,
) -> Result<(), AppError> {
    let rate = rate
        .ok_or_else(|| AppError::Refused {
            code: "vat_no_net_rate",
            message: "No net tax rate is set in the company settings".into(),
        })?;
    start(w, "netTaxRateMethod")?;
    write_rate_line(w, "suppliesPerTaxRate", rate, taxed_gross(report))?;
    write_acquisition_tax(w, report)?;
    end(w, "netTaxRateMethod")
}

fn write_effective_method(w: &mut XmlWriter, report: &VatReport) -> Result<(), AppError> {
    // Several VAT codes can share a rate; the form has one line per rate.
    let mut per_rate: BTreeMap<Decimal, Decimal> = BTreeMap::new();
    for e in report.output_entries.iter().filter(|e| e.rate > Decimal::ZERO) {
        *per_rate.entry(e.rate).or_default() += e.taxable_amount;
    }

    start(w, "effectiveReportingMethod")?;
    elem(w, "grossOrNet", "1")?; // 1 = net
    for (rate, turnover) in per_rate.iter().rev() {
        write_rate_line(w, "suppliesPerTaxRate", *rate, *turnover)?;
    }
    write_acquisition_tax(w, report)?;
    dec(w, "inputTaxMaterialAndServices", report.input_vat_material)?;
    dec(w, "inputTaxInvestments", report.input_vat_investments)?;
    end(w, "effectiveReportingMethod")
}

fn write_other_flows(
    w: &mut XmlWriter,
    subsidies: Decimal,
    donations: Decimal,
) -> Result<(), AppError> {
    start(w, "otherFlowsOfFunds")?;
    if subsidies != Decimal::ZERO {
        dec(w, "subsidies", subsidies)?;
    }
    if donations != Decimal::ZERO {
        dec(w, "donations", donations)?;
    }
    end(w, "otherFlowsOfFunds")
}
