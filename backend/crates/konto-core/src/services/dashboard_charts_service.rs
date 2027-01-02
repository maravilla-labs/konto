use super::open_sums;
use super::report_service::ReportService;
use super::exchange_rate_service::ExchangeRateService;
use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_common::enums::{InvoiceStatus, JournalStatus};
use konto_db::entities::{contact, invoice, journal_entry};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;

#[derive(Debug, Serialize, Clone)]
pub struct MonthlyAmount {
    pub month: String,
    pub amount: Decimal,
}

#[derive(Debug, Serialize, Clone)]
pub struct InvoiceAgingBucket {
    pub status: String,
    pub count: i64,
    pub total: Decimal,
}

#[derive(Debug, Serialize, Clone)]
pub struct OutstandingContact {
    pub contact_id: String,
    pub contact_name: String,
    pub outstanding_amount: Decimal,
    pub invoice_count: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct OverviewMonth {
    pub month: String,
    pub income: Decimal,
    pub expenses: Decimal,
    pub cumulative_income: Decimal,
    pub cumulative_expenses: Decimal,
}

#[derive(Debug, Serialize, Clone)]
pub struct OverviewData {
    pub year: i32,
    pub months: Vec<OverviewMonth>,
    pub total_income: Decimal,
    pub total_expenses: Decimal,
    pub difference: Decimal,
    pub available_years: Vec<i32>,
}

pub struct DashboardChartsService;

impl DashboardChartsService {
    pub async fn monthly_revenue(
        db: &DatabaseConnection,
        months: u32,
    ) -> Result<Vec<MonthlyAmount>, AppError> {
        Self::monthly(db, months, |(income, _)| income).await
    }

    pub async fn monthly_expenses(
        db: &DatabaseConnection,
        months: u32,
    ) -> Result<Vec<MonthlyAmount>, AppError> {
        Self::monthly(db, months, |(_, expenses)| expenses).await
    }

    /// The last `months` months up to the current one.
    async fn monthly(
        db: &DatabaseConnection,
        months: u32,
        side: fn((Decimal, Decimal)) -> Decimal,
    ) -> Result<Vec<MonthlyAmount>, AppError> {
        let now = chrono::Local::now().date_naive();
        let current = now.year() * 12 + now.month0() as i32;
        let first_of = |month: i32| {
            NaiveDate::from_ymd_opt(month.div_euclid(12), month.rem_euclid(12) as u32 + 1, 1).unwrap_or(now)
        };
        let wanted: Vec<NaiveDate> = (0..months as i32).rev().map(|back| first_of(current - back)).collect();
        let (Some(from), Some(end)) = (wanted.first(), first_of(current + 1).pred_opt()) else {
            return Ok(Vec::new());
        };
        let booked = ReportService::result_by_month(db, *from, end).await?;
        Ok(wanted
            .iter()
            .map(|m| MonthlyAmount {
                month: format!("{:04}-{:02}", m.year(), m.month()),
                amount: side(booked.get(&(m.year(), m.month())).copied().unwrap_or_default()),
            })
            .collect())
    }

    pub async fn overview(
        db: &DatabaseConnection,
        year: i32,
    ) -> Result<OverviewData, AppError> {
        let from_date = NaiveDate::from_ymd_opt(year, 1, 1)
            .ok_or_else(|| AppError::Validation("Invalid year".to_string()))?;
        let to_date = NaiveDate::from_ymd_opt(year, 12, 31)
            .ok_or_else(|| AppError::Validation("Invalid year".to_string()))?;
        let booked = ReportService::result_by_month(db, from_date, to_date).await?;

        // Build cumulative
        let mut cum_income = Decimal::ZERO;
        let mut cum_expenses = Decimal::ZERO;
        let mut months = Vec::with_capacity(12);

        for m in 1..=12u32 {
            let (inc, exp) = booked.get(&(year, m)).copied().unwrap_or_default();
            cum_income += inc;
            cum_expenses += exp;
            months.push(OverviewMonth {
                month: format!("{:04}-{:02}", year, m),
                income: inc,
                expenses: exp,
                cumulative_income: cum_income,
                cumulative_expenses: cum_expenses,
            });
        }

        // Available years: distinct years from journal entries
        let all_entries: Vec<journal_entry::Model> = journal_entry::Entity::find()
            .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut year_set: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
        for entry in &all_entries {
            year_set.insert(entry.date.year());
        }
        // Always include current year
        year_set.insert(chrono::Local::now().date_naive().year());
        let available_years: Vec<i32> = year_set.into_iter().rev().collect();

        Ok(OverviewData {
            year,
            months,
            total_income: cum_income,
            total_expenses: cum_expenses,
            difference: cum_income - cum_expenses,
            available_years,
        })
    }

    pub async fn invoice_aging(
        db: &DatabaseConnection,
    ) -> Result<Vec<InvoiceAgingBucket>, AppError> {
        let invoices: Vec<invoice::Model> = invoice::Entity::find()
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        use std::collections::HashMap;
        let mut buckets: HashMap<String, (i64, Decimal)> = HashMap::new();

        for inv in invoices {
            let entry = buckets.entry(inv.status.clone()).or_insert((0, Decimal::ZERO));
            entry.0 += 1;
            // What is booked keeps its rate; a draft takes what is known, if anything.
            let booked = match &inv.journal_entry_id {
                Some(id) => konto_db::entities::journal_entry::Entity::find_by_id(id)
                    .one(db)
                    .await
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .and_then(|e| e.exchange_rate),
                None => None,
            };
            let rate = match booked {
                Some(rate) => Ok(Some(rate)),
                None => ExchangeRateService::rate_to_base(db, inv.currency_id.as_deref(), inv.issue_date).await,
            };
            // A foreign amount without a rate is counted, but not added one for one.
            match rate {
                Ok(rate) => entry.1 += (inv.total * rate.unwrap_or(Decimal::ONE)).round_dp(2),
                Err(AppError::NotFound(_)) => {}
                Err(other) => return Err(other),
            }
        }

        let order = [InvoiceStatus::Draft.as_str(), InvoiceStatus::Sent.as_str(), InvoiceStatus::Overdue.as_str(), InvoiceStatus::Partial.as_str(), InvoiceStatus::Paid.as_str(), InvoiceStatus::Credited.as_str(), InvoiceStatus::Cancelled.as_str()];
        let mut result: Vec<InvoiceAgingBucket> = order
            .iter()
            .filter_map(|s| {
                buckets.get(*s).map(|(count, total)| InvoiceAgingBucket {
                    status: ToString::to_string(s),
                    count: *count,
                    total: *total,
                })
            })
            .collect();

        // Include any statuses not in the standard order
        for (status, (count, total)) in &buckets {
            if !order.contains(&status.as_str()) {
                result.push(InvoiceAgingBucket {
                    status: status.clone(),
                    count: *count,
                    total: *total,
                });
            }
        }

        Ok(result)
    }

    pub async fn top_outstanding_contacts(
        db: &DatabaseConnection,
        limit: u32,
    ) -> Result<Vec<OutstandingContact>, AppError> {
        let invoices = open_sums::invoices(db).await?;
        let names: std::collections::HashMap<String, String> = contact::Entity::find()
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .into_iter()
            .map(|c| (c.id, c.name1))
            .collect();

        use std::collections::HashMap;
        let mut map: HashMap<String, (String, Decimal, i64)> = HashMap::new();

        for (inv, open) in invoices {
            let name = names.get(&inv.contact_id).cloned().unwrap_or_else(|| "Unknown".to_string());
            let entry = map
                .entry(inv.contact_id.clone())
                .or_insert((name, Decimal::ZERO, 0));
            entry.1 += open;
            entry.2 += 1;
        }

        let mut result: Vec<OutstandingContact> = map
            .into_iter()
            .map(|(contact_id, (name, amount, count))| OutstandingContact {
                contact_id,
                contact_name: name,
                outstanding_amount: amount,
                invoice_count: count,
            })
            .collect();

        result.sort_by(|a, b| b.outstanding_amount.cmp(&a.outstanding_amount));
        result.truncate(limit as usize);

        Ok(result)
    }
}
