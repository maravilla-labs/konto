use chrono::Utc;
use konto_common::error::AppError;
use konto_common::enums::InvoiceStatus;
use konto_db::entities::{dunning_entry, dunning_level, invoice};
use konto_db::repository::dunning_repo::DunningRepo;
use rust_decimal::Decimal;
use sea_orm::{
    ColumnTrait, Condition, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use super::dunning_pending;
use super::invoice_balance::balance;
use super::dunning_notice::remind;
use super::invoice_payments::can_be_paid;

pub struct DunningService;

/// Statuses of invoices that still ask for money.
const UNPAID: [InvoiceStatus; 3] = [InvoiceStatus::Sent, InvoiceStatus::Overdue, InvoiceStatus::Partial];

#[derive(Debug, serde::Serialize)]
pub struct DunningEntryDetail {
    #[serde(flatten)]
    pub entry: dunning_entry::Model,
    pub level_name: String,
    pub level_number: i32,
}

#[derive(Debug)]
pub struct DunningRunResult {
    pub reminders_sent: u32,
    pub errors: Vec<String>,
}

impl DunningService {
    // ── Levels ──

    pub async fn list_levels(
        db: &DatabaseConnection,
    ) -> Result<Vec<dunning_level::Model>, AppError> {
        DunningRepo::find_all_levels(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn update_level(
        db: &DatabaseConnection,
        id: &str,
        days_after_due: i32,
        fee_amount: Decimal,
        subject_template: &str,
        body_template: &str,
        is_active: bool,
    ) -> Result<dunning_level::Model, AppError> {
        let existing = DunningRepo::find_level_by_id(db, id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Dunning level not found".into()))?;

        let now = Utc::now().naive_utc();
        let model = dunning_level::ActiveModel {
            id: Set(existing.id),
            level: Set(existing.level),
            days_after_due: Set(days_after_due),
            fee_amount: Set(fee_amount),
            subject_template: Set(subject_template.to_string()),
            body_template: Set(body_template.to_string()),
            is_active: Set(is_active),
            created_at: Set(existing.created_at),
            updated_at: Set(now),
        };

        DunningRepo::update_level(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    // ── Entries ──

    pub async fn get_dunning_history(
        db: &DatabaseConnection,
        invoice_id: &str,
    ) -> Result<Vec<DunningEntryDetail>, AppError> {
        let entries = DunningRepo::find_entries_by_invoice(db, invoice_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let levels = DunningRepo::find_all_levels(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let details = entries
            .into_iter()
            .map(|entry| {
                let level = levels.iter().find(|l| l.id == entry.dunning_level_id);
                DunningEntryDetail {
                    level_name: level
                        .map(|l| format!("Level {}", l.level))
                        .unwrap_or_else(|| "Unknown".into()),
                    level_number: level.map(|l| l.level).unwrap_or(0),
                    entry,
                }
            })
            .collect();

        Ok(details)
    }

    /// Send a manual reminder for a specific invoice at a given level.
    pub async fn send_reminder(
        db: &DatabaseConnection,
        invoice_id: &str,
        dunning_level_id: &str,
        send_email: bool,
        user_id: Option<&str>,
    ) -> Result<dunning_entry::Model, AppError> {
        let inv = invoice::Entity::find_by_id(invoice_id)
            .one(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Invoice not found".into()))?;

        if !can_be_paid(&inv) {
            return Err(AppError::BadRequest("Reminders are only for invoices that are not paid yet".into()));
        }

        let level = DunningRepo::find_level_by_id(db, dunning_level_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Dunning level not found".into()))?;

        if let Some(why) = dunning_pending::held(db, &inv, &balance(db, &inv).await?).await? {
            return Err(AppError::Refused {
                code: if why == "nothing_open" { "reminder_nothing_open" } else { "reminder_unclear" },
                message: match why {
                    "nothing_open" => "Nothing of this invoice is open.".into(),
                    _ => "A payment on the bank statement may be for this invoice. Match it first.".into(),
                },
            });
        }
        remind(db, &inv, &level, send_email, user_id, None).await
    }

    /// Run automated dunning: find overdue invoices, apply appropriate levels.
    pub async fn run_dunning(
        db: &DatabaseConnection,
    ) -> Result<DunningRunResult, AppError> {
        let levels = DunningRepo::find_active_levels(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        if levels.is_empty() {
            return Ok(DunningRunResult {
                reminders_sent: 0,
                errors: vec![],
            });
        }

        let all = Self::list_levels(db).await?;
        let today = chrono::Local::now().date_naive();
        let overdue_invoices = Self::get_overdue_invoices(db).await?;

        let mut sent = 0u32;
        let mut errors = Vec::new();

        for inv in &overdue_invoices {
            let history = DunningRepo::find_entries_by_invoice(db, &inv.id)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
            let days_overdue = (today - inv.due_date).num_days();
            let Some(level) = next_level(&levels, &reminded(&history, &all), days_overdue, today) else {
                continue;
            };
            // Held back invoices are shown in the list instead.
            if dunning_pending::held(db, inv, &balance(db, inv).await?).await?.is_some() {
                continue;
            }
            match remind(db, inv, level, true, None, Some("Automated dunning run")).await {
                Ok(_) => sent += 1,
                Err(e) => errors.push(format!("{}: {e}", inv.invoice_number.as_deref().unwrap_or(&inv.id))),
            }
        }

        for error in &errors {
            tracing::warn!("Reminder not sent: {error}");
        }

        Ok(DunningRunResult {
            reminders_sent: sent,
            errors,
        })
    }

    /// Get all invoices that are overdue (status=sent, due_date < today).
    pub async fn get_overdue_invoices(
        db: &DatabaseConnection,
    ) -> Result<Vec<invoice::Model>, AppError> {
        let today = chrono::Local::now().date_naive();

        invoice::Entity::find()
            .filter(
                Condition::all()
                    .add(invoice::Column::Status.is_in(UNPAID.map(|s| s.as_str())))
                    .add(invoice::Column::DueDate.lt(today)),
            )
            .order_by_asc(invoice::Column::DueDate)
            .all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }
}

/// Level, days after due and date of each reminder there was.
pub(super) fn reminded(
    history: &[dunning_entry::Model],
    levels: &[dunning_level::Model],
) -> Vec<(i32, i32, chrono::NaiveDate)> {
    history
        .iter()
        .filter_map(|e| {
            let level = levels.iter().find(|l| l.id == e.dunning_level_id)?;
            Some((level.level, level.days_after_due, e.sent_at.date()))
        })
        .collect()
}

/// The level the automatic run sends next: one after the other, never a later
/// one at once, and not before the time between the two levels has passed.
/// `reminded` holds level, days after due and date of each reminder there was.
pub(super) fn next_level<'a>(
    active: &'a [dunning_level::Model],
    reminded: &[(i32, i32, chrono::NaiveDate)],
    days_overdue: i64,
    today: chrono::NaiveDate,
) -> Option<&'a dunning_level::Model> {
    let last = reminded.iter().max_by_key(|(level, _, sent)| (*level, *sent));
    let next = active.iter().filter(|l| last.is_none_or(|(level, ..)| l.level > *level)).min_by_key(|l| l.level)?;
    if i64::from(next.days_after_due) > days_overdue {
        return None;
    }
    let waited = last.is_none_or(|(_, days, sent)| (today - *sent).num_days() >= i64::from(next.days_after_due - days).max(1));
    waited.then_some(next)
}
