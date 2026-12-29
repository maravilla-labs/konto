use chrono::NaiveDate;
use konto_common::error::AppError;
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::journal_xlsx::Booking;
use super::outcome::ImportOutcome;
use crate::services::report_service::ReportService;

/// Compares every skipped year opening with the balances that carried over.
pub(super) async fn check_carried(
    db: &DatabaseConnection,
    carried: &[Booking],
    out: &mut ImportOutcome,
) -> Result<(), AppError> {
    let mut openings: BTreeMap<NaiveDate, HashMap<i32, Decimal>> = BTreeMap::new();
    for b in carried {
        let balances = openings.entry(b.date).or_default();
        *balances.entry(b.debit.0).or_default() += b.amount;
        *balances.entry(b.credit.0).or_default() -= b.amount;
    }
    for (date, opening) in openings {
        let ledger: BTreeMap<i32, Decimal> = ReportService::trial_balance(db, date.pred_opt())
            .await?
            .into_iter()
            .map(|r| (r.account_number, r.balance))
            .collect();
        // 2970 and up hold the result, which Konto works out by itself.
        let accounts: BTreeSet<i32> =
            ledger.keys().chain(opening.keys()).copied().filter(|n| *n < 2970).collect();
        for n in accounts {
            let bexio = opening.get(&n).copied().unwrap_or_default();
            let konto = ledger.get(&n).copied().unwrap_or_default();
            if bexio != konto {
                out.note(format!(
                    "Opening {date}, account {n}: bexio opens with {bexio}, the bookings add up to {konto}"
                ));
            }
        }
    }
    Ok(())
}
