//! The PDF of an invoice or credit note is kept as it was issued. German books
//! hand out that file from then on; Swiss books keep making it from the current
//! data, with the copy kept beside it.

use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::issued_document::{self, ActiveModel, Column, Entity};
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::books_service::german_company;
use super::einvoice::{issue, Profile};
use super::pdf_credit_note::PdfCreditNoteService;
use super::pdf_invoice::PdfInvoiceService;
use super::read_only;

#[derive(Debug, Clone, Copy)]
pub enum Document {
    Invoice,
    CreditNote,
    InvoiceXml,
    CreditNoteXml,
}

impl Document {
    fn as_str(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::CreditNote => "credit_note",
            Self::InvoiceXml => "invoice_xml",
            Self::CreditNoteXml => "credit_note_xml",
        }
    }

    async fn draw(self, db: &DatabaseConnection, id: &str) -> Result<Vec<u8>, AppError> {
        match self {
            Self::Invoice => PdfInvoiceService::generate(db, id).await,
            Self::CreditNote => PdfCreditNoteService::generate(db, id).await,
            Self::InvoiceXml => issue::invoice_xml(db, id, Profile::XRechnung).await.map(String::into_bytes),
            Self::CreditNoteXml => issue::credit_note_xml(db, id, Profile::XRechnung).await.map(String::into_bytes),
        }
    }
}

async fn stored(
    db: &DatabaseConnection,
    kind: Document,
    id: &str,
) -> Result<Option<issued_document::Model>, AppError> {
    Entity::find()
        .filter(Column::DocumentType.eq(kind.as_str()))
        .filter(Column::DocumentId.eq(id))
        .one(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))
}

async fn keep(db: &DatabaseConnection, kind: Document, id: &str) -> Result<Vec<u8>, AppError> {
    let pdf = kind.draw(db, id).await?;
    let model = ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        document_type: Set(kind.as_str().to_string()),
        document_id: Set(id.to_string()),
        sha256: Set(format!("{:x}", Sha256::digest(&pdf))),
        pdf: Set(pdf.clone()),
        created_at: Set(Utc::now().naive_utc()),
    };
    model.insert(db).await.map_err(|e| AppError::Database(e.to_string()))?;
    Ok(pdf)
}

/// Called once a document has been issued. It is issued by then, so a PDF that
/// cannot be made is only logged; the next download tries again.
pub async fn keep_issued(db: &DatabaseConnection, kind: Document, id: &str) {
    if let Err(e) = keep(db, kind, id).await {
        tracing::warn!(document_id = %id, error = %e, "The issued PDF was not kept");
    }
    // The XRechnung is kept too, where there is enough data for one.
    let xml = match kind {
        Document::Invoice => Document::InvoiceXml,
        Document::CreditNote => Document::CreditNoteXml,
        _ => return,
    };
    if matches!(german_company(db).await, Ok(Some(_))) {
        if let Err(e) = keep(db, xml, id).await {
            tracing::debug!(document_id = %id, error = %e, "No XRechnung kept");
        }
    }
}

/// The PDF as it would be handed out, keeping nothing.
pub async fn pdf_unkept(db: &DatabaseConnection, kind: Document, id: &str) -> Result<Vec<u8>, AppError> {
    match stored(db, kind, id).await? {
        Some(document) => Ok(document.pdf),
        None => kind.draw(db, id).await,
    }
}

/// The PDF to hand out. `draft` documents are always made from current data.
pub async fn pdf(
    db: &DatabaseConnection,
    kind: Document,
    id: &str,
    draft: bool,
) -> Result<Vec<u8>, AppError> {
    if draft || german_company(db).await?.is_none() {
        return kind.draw(db, id).await;
    }
    match stored(db, kind, id).await? {
        Some(document) => Ok(document.pdf),
        // A read-only Konto hands it out without keeping it.
        None if read_only::is_on() => kind.draw(db, id).await,
        None => keep(db, kind, id).await,
    }
}
