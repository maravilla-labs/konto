//! What a person should know before relying on a report.

use konto_common::error::AppError;
use sea_orm::DatabaseConnection;
use serde::Serialize;

use super::fiscal_year_overlap::{self, Overlap};
use super::year_openings::{self, Openings};

#[derive(Debug, Serialize)]
pub struct ReportNotices {
    pub openings: Openings,
    pub overlaps: Vec<Overlap>,
}

pub async fn find(db: &DatabaseConnection) -> Result<ReportNotices, AppError> {
    Ok(ReportNotices { openings: year_openings::find(db).await?, overlaps: fiscal_year_overlap::all(db).await? })
}
