use chrono::NaiveDate;
use konto_common::account_class::AccountClass;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, company_setting, journal_entry, journal_line, vat_prior_correction, vat_rate};
use rust_decimal::{Decimal, RoundingStrategy};
use sea_orm::*;
use std::collections::{HashMap, HashSet};

use super::report_service::ReportService;
use super::report_types::{PriorCorrection, VatReport, VatReportEntry};

/// Round to centimes, half away from zero (kaufmännisch).
pub(super) fn round_centimes(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// VAT category of services bought abroad (Bezugsteuer, Ziffer 382/383).
pub(super) const ACQUISITION: &str = "acquisition";

/// Purchases sit on asset and expense accounts; everything else is a sale.
pub(super) fn is_purchase(rate: &vat_rate::Model, acct: &account::Model) -> bool {
    rate.vat_type == "input"
        || rate.vat_category == ACQUISITION
        || matches!(acct.account_type.as_str(), "asset" | "expense")
}

/// Material, goods and services (Ziffer 400). Investments and other operating
/// costs belong to Ziffer 405.
fn is_material(acct: &account::Model) -> bool {
    AccountClass::parse(&acct.account_class) == AccountClass::Material
}

impl ReportService {
    pub async fn vat_report(
        db: &DatabaseConnection,
        from_date: NaiveDate,
        to_date: NaiveDate,
    ) -> Result<VatReport, AppError> {
        let db_err = |e: DbErr| AppError::Database(e.to_string());

        let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
        let vat_method = settings.as_ref().map_or("effective", |s| s.vat_method.as_str());
        let flat_pct = settings.as_ref().and_then(|s| s.flat_rate_percentage);

        let rates: HashMap<String, vat_rate::Model> = vat_rate::Entity::find()
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(|v| (v.id.clone(), v))
            .collect();

        // Entries of returns already handed in are listed on their own, unless
        // they count on a later day (a bill received after the return).
        let noted = vat_prior_correction::Entity::find().all(db).await.map_err(db_err)?;
        let here = |day: NaiveDate| from_date <= day && day <= to_date;
        let moved: Vec<&str> = noted.iter()
            .filter(|c| c.counted_on.is_some_and(here))
            .map(|c| c.journal_entry_id.as_str())
            .collect();
        let filed: HashSet<&str> = noted.iter()
            .filter(|c| !c.counted_on.is_some_and(here))
            .map(|c| c.journal_entry_id.as_str())
            .collect();

        let rows: Vec<(journal_line::Model, Option<account::Model>)> = journal_line::Entity::find()
            .inner_join(journal_entry::Entity)
            .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
            .filter(
                Condition::any()
                    .add(journal_entry::Column::Date.between(from_date, to_date))
                    .add(journal_entry::Column::Id.is_in(moved)),
            )
            .filter(journal_line::Column::VatRateId.is_not_null())
            .find_also_related(account::Entity)
            .all(db)
            .await
            .map_err(db_err)?;

        // Signed net amounts: a credit note or refund sits on the opposite side
        // of the account and has to reduce the total, not add to it.
        let mut sales: HashMap<&str, Decimal> = HashMap::new();
        let mut material: HashMap<&str, Decimal> = HashMap::new();
        let mut investments: HashMap<&str, Decimal> = HashMap::new();
        for (line, acct) in &rows {
            let (Some(rate), Some(acct)) =
                (line.vat_rate_id.as_ref().and_then(|id| rates.get(id)), acct)
            else {
                continue;
            };
            let debit = line.debit_amount - line.credit_amount;
            if filed.contains(line.journal_entry_id.as_str()) {
                continue;
            }
            let (bucket, amount) = if !is_purchase(rate, acct) {
                (&mut sales, -debit)
            } else if is_material(acct) {
                (&mut material, debit)
            } else {
                (&mut investments, debit)
            };
            *bucket.entry(rate.id.as_str()).or_default() += amount;
        }

        let entry = |rate: &vat_rate::Model, vat_type: &str, taxable: Decimal| VatReportEntry {
            vat_code: rate.code.clone(),
            vat_name: rate.name.clone(),
            rate: rate.rate,
            vat_type: vat_type.to_string(),
            vat_category: rate.vat_category.clone(),
            taxable_amount: taxable,
            vat_amount: round_centimes(taxable * rate.rate / Decimal::ONE_HUNDRED),
        };

        let mut output_entries = Vec::new();
        let mut input_entries = Vec::new();
        let mut acquisition_entries = Vec::new();
        let mut input_vat_material = Decimal::ZERO;
        let mut total_input_vat = Decimal::ZERO;
        for rate in rates.values() {
            let id = rate.id.as_str();
            if let Some(taxable) = sales.get(id) {
                output_entries.push(entry(rate, "output", *taxable));
            }
            let (mat, inv) = (material.get(id).copied(), investments.get(id).copied());
            if mat.is_some() || inv.is_some() {
                let mat = mat.unwrap_or_default();
                let e = entry(rate, "input", mat + inv.unwrap_or_default());
                input_vat_material += round_centimes(mat * rate.rate / Decimal::ONE_HUNDRED);
                total_input_vat += e.vat_amount;
                if rate.vat_category == ACQUISITION {
                    acquisition_entries
                        .push(VatReportEntry { vat_type: ACQUISITION.into(), ..e.clone() });
                }
                input_entries.push(e);
            }
        }
        output_entries.sort_by(|a, b| a.vat_code.cmp(&b.vat_code));
        input_entries.sort_by(|a, b| a.vat_code.cmp(&b.vat_code));
        acquisition_entries.sort_by(|a, b| a.vat_code.cmp(&b.vat_code));

        let total_output_taxable: Decimal = output_entries.iter().map(|e| e.taxable_amount).sum();
        let total_output_vat: Decimal = output_entries.iter().map(|e| e.vat_amount).sum();
        let acquisition_tax: Decimal = acquisition_entries.iter().map(|e| e.vat_amount).sum();
        let total_input_taxable: Decimal = input_entries.iter().map(|e| e.taxable_amount).sum();

        let supplies = |categories: &[&str]| -> Decimal {
            output_entries.iter()
                .filter(|e| categories.contains(&e.vat_category.as_str()))
                .map(|e| e.taxable_amount)
                .sum()
        };
        let supplies_to_foreign = supplies(&["zero_export"]);
        // A reverse charge supply is one whose place is the recipient's, abroad.
        let supplies_abroad = supplies(&["zero_abroad", "zero_reverse_charge"]);

        let mut report = VatReport {
            vat_method: vat_method.to_string(),
            total_output_taxable,
            total_output_vat,
            total_input_taxable,
            total_input_vat,
            input_vat_material,
            input_vat_investments: total_input_vat - input_vat_material,
            net_vat_owed: total_output_vat + acquisition_tax - total_input_vat,
            acquisition_tax,
            flat_rate_percentage: flat_pct,
            gross_revenue: None,
            flat_rate_vat_owed: None,
            collected_vat: None,
            saldo_ertrag: None,
            prior_corrections: Self::prior_corrections(db, &noted, (from_date, to_date), vat_method, &rates)
                .await?
                .into_iter()
                .filter_map(|((period_from, period_to, kind, id), amount)| {
                    let rate = rates.get(&id)?;
                    Some(PriorCorrection {
                        period_from,
                        period_to,
                        kind: kind.into(),
                        vat_code: rate.code.clone(),
                        rate: rate.rate,
                        taxable_amount: amount,
                        vat_amount: round_centimes(amount * rate.rate / Decimal::ONE_HUNDRED),
                    })
                })
                .filter(|c| !c.taxable_amount.is_zero())
                .collect(),
            output_entries,
            input_entries,
            acquisition_entries,
            supplies_to_foreign,
            supplies_abroad,
            without_code: super::vat_uncoded::without_code(db, from_date, to_date).await?,
        };

        // Net tax rate method (Saldosteuersatz): a fixed percentage of taxed
        // turnover including VAT. Exports and other 0% supplies are deducted
        // first, so they are not part of the base.
        if let (true, Some(pct)) = (vat_method == "flat_rate", flat_pct) {
            let owed = round_centimes(taxed_gross(&report) * pct / Decimal::ONE_HUNDRED);
            // Acquisition tax is owed on top and cannot be deducted.
            report.net_vat_owed = owed + acquisition_tax;
            report.gross_revenue = Some(total_output_taxable + total_output_vat);
            report.flat_rate_vat_owed = Some(owed);
            report.collected_vat = Some(total_output_vat);
            report.saldo_ertrag = Some(total_output_vat - owed);
        }

        Ok(report)
    }
}

/// Turnover including VAT of all supplies taxed above 0%.
pub(super) fn taxed_gross(report: &VatReport) -> Decimal {
    report
        .output_entries
        .iter()
        .filter(|e| e.rate > Decimal::ZERO)
        .map(|e| e.taxable_amount + e.vat_amount)
        .sum()
}
