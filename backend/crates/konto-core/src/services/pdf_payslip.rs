use konto_common::error::AppError;
use konto_db::entities::company_setting;
use konto_db::repository::payroll_run_line_repo::PayrollRunLineRepo;
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;

use super::language::normalize_or_default;
use super::payroll_bvg::bvg_total_rate;
use super::payroll_details::PayrollLineDetails;
use super::payslip_data::{fetch_data, PayslipData};
use super::payslip_details::{deduction, esc, fmt_money, fmt_rate, PayslipNotes};
use super::payslip_labels::payslip_labels;

pub struct PdfPayslipService;

impl PdfPayslipService {
    pub async fn generate(
        db: &DatabaseConnection,
        run_id: &str,
        employee_id: &str,
    ) -> Result<Vec<u8>, AppError> {
        let data = fetch_data(db, run_id, employee_id).await?;
        render_typst_pdf(&data)
    }

    /// The text of the payslip before it becomes a PDF.
    pub async fn source(
        db: &DatabaseConnection,
        run_id: &str,
        employee_id: &str,
    ) -> Result<String, AppError> {
        Ok(build_typst_source(&fetch_data(db, run_id, employee_id).await?))
    }

    pub async fn generate_all(
        db: &DatabaseConnection,
        run_id: &str,
    ) -> Result<Vec<(String, Vec<u8>)>, AppError> {
        let lines = PayrollRunLineRepo::find_by_run(db, run_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut results = Vec::new();
        for line in &lines {
            let data = fetch_data(db, run_id, &line.employee_id).await?;
            let name = format!("{}-{}", data.employee.last_name, data.employee.first_name);
            results.push((name, render_typst_pdf(&data)?));
        }
        Ok(results)
    }
}

fn render_typst_pdf(data: &PayslipData) -> Result<Vec<u8>, AppError> {
    use typst::layout::PagedDocument;
    use typst_as_lib::TypstEngine;
    use typst_as_lib::typst_kit_options::TypstKitFontOptions;

    let typst_source = build_typst_source(data);

    let mut binaries: Vec<(&str, Vec<u8>)> = Vec::new();
    if let Some(logo) = load_logo(&data.settings) {
        binaries.push(("logo.png", logo));
    }
    let bin_refs: Vec<(&str, &[u8])> = binaries
        .iter()
        .map(|(name, data)| (*name, data.as_slice()))
        .collect();

    let font_opts = TypstKitFontOptions::new()
        .include_system_fonts(true)
        .include_embedded_fonts(true);

    let engine = TypstEngine::builder()
        .main_file(typst_source.as_str())
        .search_fonts_with(font_opts)
        .with_static_file_resolver(bin_refs)
        .build();

    let doc: PagedDocument = engine
        .compile()
        .output
        .map_err(|e| AppError::Internal(format!("Typst compile error: {e}")))?;

    let pdf = typst_pdf::pdf(&doc, &Default::default())
        .map_err(|e| AppError::Internal(format!("PDF generation failed: {e:?}")))?;
    Ok(pdf)
}

fn build_typst_source(data: &PayslipData) -> String {
    let s = &data.settings;
    let e = &data.employee;
    let l = &data.line;
    let r = &data.run;
    let ps = &data.payroll_settings;
    let t = payslip_labels(&normalize_or_default(e.language.as_deref(), &s.ui_language));

    let has_logo = load_logo(s).is_some();
    let logo_block = if has_logo {
        r#"#image("logo.png", width: 35mm)"#.to_string()
    } else {
        let name = s.trade_name.as_deref().unwrap_or(&s.legal_name);
        format!(r#"#text(size: 16pt, weight: "bold")[{}]"#, esc(name))
    };

    // The line break is Typst, so only the parts are escaped.
    let company_addr = format!("{}\\\n{} {}", esc(&s.street), esc(&s.postal_code), esc(&s.city));

    let period = format!("{} {}", t.month(r.period_month), r.period_year);

    let total_deductions = l.ahv_employee + l.alv_employee + l.bvg_employee
        + l.nbu_employee + l.ktg_employee + l.quellensteuer;

    // Calculate BVG effective rate for display
    let bvg_ee_share = Decimal::from(100) - ps.bvg_employer_share_pct;
    let details = PayrollLineDetails::read(l.details.as_deref());
    let bvg_rate = details
        .as_ref()
        .map_or_else(|| bvg_total_rate(e.date_of_birth, None, r.run_date, ps), |d| d.bvg_rate);
    let bvg_ee_display_rate = bvg_rate * bvg_ee_share / Decimal::from(100);
    let notes = PayslipNotes::new(l, details.as_ref(), &t);

    let qs_row = if !l.quellensteuer.is_zero() {
        let qs_rate = e.quellensteuer_rate.unwrap_or(Decimal::ZERO);
        format!(
            "  [{name} ({qs_rate}%){note}], [#align(right)[\\- {qs_amt}]],\n",
            name = t.withholding,
            note = notes.withholding,
            qs_rate = fmt_rate(qs_rate),
            qs_amt = fmt_money(l.quellensteuer),
        )
    } else {
        String::new()
    };

    let child_row = if !l.child_allowance.is_zero() {
        format!("  [{}], [#align(right)[\\+ {}]],\n", t.child_allowances, fmt_money(l.child_allowance))
    } else {
        String::new()
    };
    // Each corrected month, with what it adds to the pay.
    let corrected: String = details
        .iter()
        .flat_map(|d| &d.corrections)
        .map(|c| {
            let label = t.correction.replace("{period}", &format!("{:02}/{}", c.month, c.year));
            let sign = if c.difference.payout_amount < Decimal::ZERO { "\\- " } else { "\\+ " };
            format!(
                "  [{label}], [#align(right)[{sign}{}]],\n  [#text(size: 7.5pt, fill: gray)[{} {}, {} {}]], [],\n",
                fmt_money(c.difference.payout_amount.abs()),
                t.correction_gross, fmt_money(c.difference.gross_salary),
                t.correction_deductions, fmt_money(c.difference.deductions()),
            )
        })
        .collect();
    let set_off = details.as_ref().map(|d| d.set_off).unwrap_or_default();
    let set_off = if set_off.is_zero() {
        String::new()
    } else {
        format!("  [{}], [#align(right)[\\- {}]],\n", t.set_off, fmt_money(set_off))
    };
    let child_row = format!("{child_row}{corrected}{set_off}");

    format!(
        r##"#set page(paper: "a4", margin: (top: 20mm, bottom: 20mm, left: 25mm, right: 25mm))
#set text(size: 9pt, font: "Noto Sans")

#grid(
  columns: (1fr, auto),
  align(left)[
    {logo_block}
    #v(2pt)
    #text(size: 8pt, fill: gray)[{company_addr}]
  ],
  align(right)[
    #text(size: 8pt, fill: gray)[{legal}]
  ],
)

#v(10mm)

#grid(
  columns: (1fr, 1fr),
  [
    #text(weight: "bold")[{emp_name}]\
    {emp_addr}\
    {emp_postal} {emp_city}
  ],
  align(right)[
    #text(size: 8pt)[
      {l_ahv_no}: {ahv}\
      {l_entry}: {entry}\
      {l_workload}: {pensum}%
    ]
  ],
)

#v(8mm)
#text(size: 14pt, weight: "bold")[{l_title} {period}]
#v(6mm)

#table(
  columns: (1fr, 100pt),
  stroke: none,
  inset: (x: 4pt, y: 5pt),
  table.hline(stroke: 0.6pt),
{gross_rows}  [*{l_gross}*], [#align(right)[*{gross}*]],
  table.hline(stroke: 0.4pt),
)

#v(4mm)

#table(
  columns: (1fr, 100pt),
  stroke: none,
  inset: (x: 4pt, y: 5pt),
  table.hline(stroke: 0.6pt),
  table.header([*{l_deductions}*], []),
  table.hline(stroke: 0.4pt),
  [{l_ahv} ({ahv_rate}%){ahv_note}], [#align(right)[{ahv_ee}]],
  [{l_alv} ({alv_rate}%){alv_note}], [#align(right)[\- {alv_ee}]],
  [{l_bvg} ({bvg_rate}%)], [#align(right)[\- {bvg_ee}]],
  [{l_nbu} ({nbu_rate}%){nbu_note}], [#align(right)[\- {nbu_ee}]],
  [{l_ktg} ({ktg_rate}%)], [#align(right)[\- {ktg_ee}]],
{qs_row}  table.hline(stroke: 0.4pt),
  [*{l_total}*], [#align(right)[*\- {total_ded}*]],
  table.hline(stroke: 0.6pt),
)

#v(4mm)

#table(
  columns: (1fr, 100pt),
  stroke: none,
  inset: (x: 4pt, y: 5pt),
  table.hline(stroke: 0.6pt),
  [*{l_net}*], [#align(right)[*{net}*]],
{child_row}  table.hline(stroke: 0.4pt),
  [*#text(size: 11pt)[{l_payout}]*], [#align(right)[*#text(size: 11pt)[{payout}]*]],
  table.hline(stroke: 0.6pt),
)

#v(10mm)
#line(length: 100%, stroke: 0.3pt + gray)
#text(size: 7pt, fill: gray)[
  {l_payout_to}: {iban}\
  {l_created}: {created}
]
"##,
        logo_block = logo_block,
        l_ahv_no = t.ahv_number,
        l_entry = t.entry,
        l_workload = t.workload,
        l_title = t.title,
        l_gross = t.gross,
        l_deductions = t.deductions,
        l_ahv = t.ahv,
        l_alv = t.alv,
        l_bvg = t.bvg,
        l_nbu = t.nbu,
        l_ktg = t.ktg,
        l_total = t.total_deductions,
        l_net = t.net,
        l_payout = t.payout,
        l_payout_to = t.payout_to,
        l_created = t.created,
        company_addr = company_addr,
        legal = esc(&s.legal_name),
        emp_name = esc(&format!("{} {}", e.first_name, e.last_name)),
        emp_addr = esc(&e.street),
        emp_postal = esc(&e.postal_code),
        emp_city = esc(&e.city),
        ahv = esc(&e.ahv_number),
        entry = e.employment_start.format("%d.%m.%Y"),
        pensum = e.employment_percentage,
        period = period,
        gross_rows = notes.gross_rows,
        ahv_note = notes.ahv,
        alv_note = notes.alv,
        nbu_note = notes.nbu,
        gross = fmt_money(l.gross_salary),
        ahv_rate = fmt_rate(ps.ahv_iv_eo_rate_employee),
        ahv_ee = deduction(l.ahv_employee),
        alv_rate = fmt_rate(ps.alv_rate_employee),
        alv_ee = fmt_money(l.alv_employee),
        bvg_rate = fmt_rate(bvg_ee_display_rate),
        bvg_ee = fmt_money(l.bvg_employee),
        nbu_rate = fmt_rate(ps.nbu_rate_employee),
        nbu_ee = fmt_money(l.nbu_employee),
        ktg_rate = fmt_rate(ps.ktg_rate_employee),
        ktg_ee = fmt_money(l.ktg_employee),
        qs_row = qs_row,
        total_ded = fmt_money(total_deductions),
        net = fmt_money(l.net_salary),
        child_row = child_row,
        payout = fmt_money(l.payout_amount),
        iban = esc(&e.iban),
        created = r.run_date.format("%d.%m.%Y"),
    )
}

fn load_logo(settings: &company_setting::Model) -> Option<Vec<u8>> {
    super::logo::load(settings.logo_url.as_deref())
}
