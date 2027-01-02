//! The VAT return's list of what belongs to periods already handed in.

use chrono::NaiveDate;
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, journal_entry, journal_line, vat_prior_correction, vat_rate};
use rust_decimal::Decimal;
use sea_orm::*;
use std::collections::{BTreeMap, HashMap};

use super::report_service::ReportService;
use super::vat_report::{is_purchase, ACQUISITION};

/// Period, kind (input, output, acquisition) and VAT rate.
pub(super) type Key = (NaiveDate, NaiveDate, &'static str, String);

impl ReportService {
    /// What was noted in this time, whatever day its entry carries: an expense
    /// entered late keeps its date but shows where it was entered.
    pub(super) async fn prior_corrections(
        db: &DatabaseConnection,
        noted: &[vat_prior_correction::Model],
        (from, to): (NaiveDate, NaiveDate),
        vat_method: &str,
        rates: &HashMap<String, vat_rate::Model>,
    ) -> Result<BTreeMap<Key, Decimal>, AppError> {
        let db_err = |e: DbErr| AppError::Database(e.to_string());
        let mut sums: BTreeMap<Key, Decimal> = Default::default();
        for note in noted.iter().filter(|n| n.counted_on.is_none() && from <= n.noted_on && n.noted_on <= to) {
            let rows = journal_line::Entity::find()
                .inner_join(journal_entry::Entity)
                .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
                .filter(journal_line::Column::JournalEntryId.eq(&note.journal_entry_id))
                .filter(journal_line::Column::VatRateId.is_not_null())
                .find_also_related(account::Entity)
                .all(db)
                .await
                .map_err(db_err)?;
            for (line, acct) in rows {
                let (Some(rate), Some(acct)) = (line.vat_rate_id.as_ref().and_then(|id| rates.get(id)), acct) else {
                    continue;
                };
                let debit = line.debit_amount - line.credit_amount;
                let (kind, amount) = match is_purchase(rate, &acct) {
                    true if rate.vat_category == ACQUISITION => (ACQUISITION, debit),
                    true => ("input", debit),
                    false => ("output", -debit),
                };
                // The net tax rate method deducts no input tax: nothing to correct.
                if vat_method != "flat_rate" || kind != "input" {
                    *sums.entry((note.period_from, note.period_to, kind, rate.id.clone())).or_default() += amount;
                }
            }
        }
        Ok(sums)
    }
}
