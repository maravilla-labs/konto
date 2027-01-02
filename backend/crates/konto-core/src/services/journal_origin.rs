//! What a journal entry was made from, so its receipt can be found.
use konto_common::error::AppError;
use konto_db::entities::{credit_note, expense, expense_book_link, invoice, invoice_payment, payroll_run};
use sea_orm::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// expense, invoice, credit_note or payroll_run
    pub kind: &'static str,
    pub id: String,
    /// Number or name, to show.
    pub label: String,
}

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub async fn find(db: &DatabaseConnection, entry_id: &str) -> Result<Vec<Origin>, AppError> {
    let mut found = Vec::new();
    let mut add = |kind, id: String, label: Option<String>| {
        found.push(Origin { kind, label: label.unwrap_or_else(|| id.clone()), id });
    };

    let linked = expense_book_link::Entity::find_by_id(entry_id).one(db).await.map_err(db_err)?;
    let of_entry = Condition::any().add(expense::Column::JournalEntryId.eq(entry_id)).add(expense::Column::PaymentJournalEntryId.eq(entry_id))
        .add(expense::Column::Id.is_in(linked.map(|l| l.expense_id)));
    for e in expense::Entity::find().filter(of_entry).all(db).await.map_err(db_err)? {
        add("expense", e.id, Some(format!("{} {}", e.expense_number.unwrap_or_default(), e.description).trim().to_string()));
    }

    let paid = invoice_payment::Entity::find().filter(invoice_payment::Column::JournalEntryId.eq(entry_id)).all(db).await.map_err(db_err)?;
    let of_entry = Condition::any().add(invoice::Column::JournalEntryId.eq(entry_id)).add(invoice::Column::PaymentJournalEntryId.eq(entry_id))
        .add(invoice::Column::Id.is_in(paid.into_iter().map(|p| p.invoice_id)));
    for i in invoice::Entity::find().filter(of_entry).all(db).await.map_err(db_err)? {
        add("invoice", i.id, i.invoice_number);
    }

    for c in credit_note::Entity::find().filter(credit_note::Column::JournalEntryId.eq(entry_id)).all(db).await.map_err(db_err)? {
        add("credit_note", c.id, c.credit_note_number);
    }
    for r in payroll_run::Entity::find().filter(payroll_run::Column::JournalEntryId.eq(entry_id)).all(db).await.map_err(db_err)? {
        add("payroll_run", r.id, Some(format!("{:02}/{}", r.period_month, r.period_year)));
    }
    Ok(found)
}
