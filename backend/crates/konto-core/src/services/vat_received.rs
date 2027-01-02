//! A supplier bill that arrived after the return of its date was handed in: its
//! input tax arises on receipt (MWSTG Art. 40, agreed consideration), so it
//! counts in the return of that day. The entry keeps its date.

use chrono::NaiveDate;
use konto_common::error::AppError;
use konto_db::entities::{expense, vat_prior_correction};
use sea_orm::*;

use super::vat_filing;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub async fn set(
    db: &DatabaseConnection,
    expense_id: &str,
    received: Option<NaiveDate>,
) -> Result<expense::Model, AppError> {
    let found = expense::Entity::find_by_id(expense_id).one(db).await.map_err(db_err)?;
    let mut model: expense::ActiveModel = found.ok_or_else(|| AppError::NotFound("Expense not found".into()))?.into();
    model.bill_received_on = Set(received);
    model.update(db).await.map_err(db_err)
}

/// The day the input tax of this expense counts on, if it is not its date: the
/// bill came after the return was handed in, and the return of the day it came
/// is still open.
pub(super) async fn later_day(db: &impl ConnectionTrait, exp: &expense::Model) -> Result<Option<NaiveDate>, AppError> {
    let Some(received) = exp.bill_received_on else { return Ok(None) };
    let returns = vat_filing::list(db).await?;
    let of = |day| returns.iter().find(|r| r.from_date <= day && day <= r.to_date);
    let late = of(exp.expense_date).is_some_and(|r| received > r.filed_on);
    Ok((late && of(received).is_none()).then_some(received))
}

/// For the approval entry, once it is posted.
pub(super) async fn apply(db: &impl ConnectionTrait, exp: &expense::Model, entry_id: &str) -> Result<(), AppError> {
    match later_day(db, exp).await? {
        Some(day) => count_on(db, entry_id, day).await,
        None => Ok(()),
    }
}

/// Whether the entry counts in the figures of a later day.
pub(super) async fn is_moved(db: &impl ConnectionTrait, entry_id: &str) -> Result<bool, AppError> {
    let found = vat_prior_correction::Entity::find_by_id(entry_id).one(db).await.map_err(db_err)?;
    Ok(found.is_some_and(|n| n.counted_on.is_some()))
}

/// What takes a moved entry back counts where it is entered, like the entry itself.
pub(super) async fn follow(db: &impl ConnectionTrait, entry_id: &str, counter_id: &str) -> Result<(), AppError> {
    let today = chrono::Local::now().date_naive();
    if is_moved(db, entry_id).await? && vat_filing::covering(db, today).await?.is_none() {
        count_on(db, counter_id, today).await?;
    }
    Ok(())
}

async fn count_on(db: &impl ConnectionTrait, entry_id: &str, day: NaiveDate) -> Result<(), AppError> {
    vat_prior_correction::Entity::update_many()
        .col_expr(vat_prior_correction::Column::CountedOn, sea_orm::sea_query::Expr::value(day))
        .filter(vat_prior_correction::Column::JournalEntryId.eq(entry_id))
        .exec(db)
        .await
        .map_err(db_err)?;
    Ok(())
}
