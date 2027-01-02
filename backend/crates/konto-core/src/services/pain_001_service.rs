use konto_common::error::AppError;
use konto_common::enums::PayrollRunStatus;
use konto_db::entities::company_setting;
use konto_db::repository::bank_account_repo::BankAccountRepo;
use konto_db::repository::payroll_run_repo::PayrollRunRepo;
use konto_db::repository::payroll_setting_repo::PayrollSettingRepo;
use konto_db::repository::payout_entry_repo::PayoutEntryRepo;
use konto_db::repository::settings_repo::SettingsRepo;
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;

use super::iban::normalize_iban;
use super::pain_001_payment::{Party, Payment, Remittance};
use super::pain_001_xml::{write_pain_001, Batch, Debtor};

pub struct Pain001Service;

impl Pain001Service {
    pub async fn generate(
        db: &DatabaseConnection,
        payroll_run_id: &str,
    ) -> Result<Vec<u8>, AppError> {
        let run = PayrollRunRepo::find_by_id(db, payroll_run_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Payroll run not found".into()))?;

        if run.status != PayrollRunStatus::Approved.as_str() && run.status != PayrollRunStatus::Paid.as_str() {
            return Err(AppError::Validation(format!(
                "Cannot export pain.001 for run with status '{}'. Must be 'approved' or 'paid'.",
                run.status
            )));
        }

        let entries = PayoutEntryRepo::find_by_run_id(db, payroll_run_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        if entries.is_empty() {
            return Err(AppError::Validation(
                "No payout entries found. Generate payouts first.".into(),
            ));
        }

        let settings = SettingsRepo::find(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Company settings not found".into()))?;

        let payroll_settings = PayrollSettingRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .pop()
            .ok_or_else(|| AppError::NotFound("Payroll settings not found".into()))?;

        let bank_account_id = payroll_settings
            .payment_bank_account_id
            .as_ref()
            .ok_or_else(|| {
                AppError::Refused {
                    code: "payroll_no_payment_account",
                    message: "Payment bank account not configured in payroll settings".into(),
                }
            })?;

        let bank_account = BankAccountRepo::find_by_id(db, bank_account_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Payment bank account not found".into()))?;

        // Salaries go out on the last business day, or today if that has passed.
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let execution_date = last_business_day(run.period_year, run.period_month as u32).max(today);

        let payments: Vec<Payment> = entries
            .iter()
            .filter(|e| e.amount > Decimal::ZERO)
            .map(|e| Payment {
                end_to_end_id: e.payment_reference.clone(),
                amount: e.amount,
                currency: "CHF".into(),
                creditor: Party {
                    name: e.recipient_name.clone(),
                    street: e.recipient_street.clone(),
                    postal_code: e.recipient_postal_code.clone(),
                    city: e.recipient_city.clone(),
                    country: e.recipient_country.clone(),
                },
                iban: normalize_iban(&e.iban),
                bic: e.bic.clone(),
                remittance: Remittance::Message(format!(
                    "Lohn {:02} {}",
                    run.period_month, run.period_year
                )),
            })
            .collect();
        if payments.is_empty() {
            return Err(AppError::Validation("There is nothing to pay out in this run.".into()));
        }

        let debtor = Debtor {
            party: company_party(&settings),
            iban: bank_account.iban,
            bic: bank_account.bic,
            clearing_number: payroll_settings.company_clearing_number,
        };
        let batch = Batch {
            execution_date,
            category_purpose: Some("SALA"),
            single_booking: false,
            payments: &payments,
        };
        Ok(write_pain_001(&debtor, &batch)?.xml)
    }
}

pub(super) fn company_party(s: &company_setting::Model) -> Party {
    Party {
        name: s.legal_name.clone(),
        street: s.street.clone(),
        postal_code: s.postal_code.clone(),
        city: s.city.clone(),
        country: super::country::code(&s.country),
    }
}

#[allow(clippy::expect_used)]
fn last_business_day(year: i32, month: u32) -> String {
    use chrono::{Datelike, NaiveDate};

    let fallback = NaiveDate::from_ymd_opt(year, month, 28)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 1, 28).expect("Jan 28 is always valid"));

    let next_month = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };

    let last_day = next_month
        .unwrap_or(fallback)
        .pred_opt()
        .unwrap_or(fallback);

    // Walk backwards from the last day to find a weekday
    let mut d = last_day;
    while d.weekday() == chrono::Weekday::Sat || d.weekday() == chrono::Weekday::Sun {
        d = d.pred_opt().unwrap_or(d);
    }

    d.format("%Y-%m-%d").to_string()
}
