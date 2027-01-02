use axum::extract::{Multipart, Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::journal_attachment_service::JournalAttachmentService;

use crate::dto::journal_attachment::JournalAttachmentResponse;
use crate::files::{disposition, uploaded};
use crate::state::AppState;

#[utoipa::path(
    get, path = "/api/v1/journal/{id}/attachments",
    responses((status = 200, body = Vec<JournalAttachmentResponse>)),
    security(("bearer" = [])),
    tag = "journal"
)]
pub async fn list_attachments(
    State(state): State<AppState>,
    Path(entry_id): Path<String>,
) -> Result<Json<Vec<JournalAttachmentResponse>>, AppError> {
    let attachments =
        JournalAttachmentService::list_by_entry(&state.db, &entry_id).await?;
    let data = attachments.into_iter().map(JournalAttachmentResponse::from).collect();
    Ok(Json(data))
}

/// Multipart form with the field `file`, up to 10 MB.
#[utoipa::path(
    post, path = "/api/v1/journal/{id}/attachments",
    responses((status = 200, body = JournalAttachmentResponse)),
    security(("bearer" = [])),
    tag = "journal"
)]
pub async fn upload_attachment(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(entry_id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<JournalAttachmentResponse>, AppError> {
    let file = uploaded(&mut multipart).await?;

    let att = JournalAttachmentService::upload(
        &state.db,
        state.storage.as_ref(),
        &entry_id,
        &file.name,
        &file.data,
        file.mime,
        Some(&claims.sub),
    )
    .await?;

    AuditService::log(
        &state.db,
        Some(&claims.sub),
        "create",
        "journal_attachment",
        Some(&att.id),
        None,
        None,
    )
    .await?;

    Ok(Json(JournalAttachmentResponse::from(att)))
}

#[utoipa::path(
    get, path = "/api/v1/journal/attachments/{id}/download",
    responses((status = 200, content_type = "application/octet-stream")),
    security(("bearer" = [])),
    tag = "journal"
)]
pub async fn download_attachment(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let (att, data) =
        JournalAttachmentService::download(&state.db, state.storage.as_ref(), &id).await?;

    Ok((
        [
            (header::CONTENT_TYPE, att.mime_type),
            (
                header::CONTENT_DISPOSITION,
                disposition("attachment", &att.file_name),
            ),
        ],
        data,
    ))
}

/// The same file, to be shown instead of saved.
#[utoipa::path(
    get, path = "/api/v1/journal/attachments/{id}/preview",
    responses((status = 200, content_type = "application/octet-stream")),
    security(("bearer" = [])),
    tag = "journal"
)]
pub async fn preview_attachment(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let (att, data) =
        JournalAttachmentService::download(&state.db, state.storage.as_ref(), &id).await?;

    Ok((
        [
            (header::CONTENT_TYPE, att.mime_type),
            (
                header::CONTENT_DISPOSITION,
                disposition("inline", &att.file_name),
            ),
        ],
        data,
    ))
}

#[utoipa::path(
    delete, path = "/api/v1/journal/attachments/{id}",
    responses((status = 204)),
    security(("bearer" = [])),
    tag = "journal"
)]
pub async fn delete_attachment(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<(), AppError> {
    JournalAttachmentService::delete(&state.db, state.storage.as_ref(), &id).await?;

    AuditService::log(
        &state.db,
        Some(&claims.sub),
        "delete",
        "journal_attachment",
        Some(&id),
        None,
        None,
    )
    .await?;

    Ok(())
}
