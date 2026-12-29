use axum::extract::State;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_common::enums::UserRole;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::email_service::{EmailService, NewSettings};
use konto_core::services::provided_mail;

use crate::dto::email::{EmailSettingsResponse, ProvidedEmailResponse, TestEmailRequest, UpdateEmailSettingsRequest};
use crate::state::AppState;

#[utoipa::path(
    get, path = "/api/v1/settings/email",
    responses((status = 200, body = EmailSettingsResponse)),
    security(("bearer" = []))
)]
pub async fn get_email_settings(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    let settings = EmailService::get_settings(&state.db).await?;
    match settings {
        Some(s) => Ok(Json(serde_json::to_value(EmailSettingsResponse::from(s))
            .map_err(|e| AppError::Internal(format!("Failed to serialize email settings: {e}")))?)),
        None => Ok(Json(serde_json::json!(null))),
    }
}

/// Who emails come from without an own mail server; `null` if nobody provides one.
#[utoipa::path(
    get, path = "/api/v1/settings/email/provided",
    responses((status = 200, body = Option<ProvidedEmailResponse>)),
    security(("bearer" = []))
)]
pub async fn get_provided_email(
    State(state): State<AppState>,
) -> Result<Json<Option<ProvidedEmailResponse>>, AppError> {
    let settings = provided_mail::settings(&state.db).await?;
    Ok(Json(settings.map(|s| ProvidedEmailResponse {
        from_name: s.from_name,
        from_email: s.from_email,
        reply_to_email: s.reply_to_email,
    })))
}

#[utoipa::path(
    put, path = "/api/v1/settings/email",
    request_body = UpdateEmailSettingsRequest,
    responses((status = 200, body = EmailSettingsResponse)),
    security(("bearer" = []))
)]
pub async fn update_email_settings(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<UpdateEmailSettingsRequest>,
) -> Result<Json<EmailSettingsResponse>, AppError> {
    if claims.role != UserRole::Admin {
        return Err(AppError::Forbidden("Admin access required".to_string()));
    }

    let settings = EmailService::update_settings(
        &state.db,
        NewSettings {
            provider: body.provider,
            smtp_host: body.smtp_host,
            smtp_port: body.smtp_port,
            smtp_username: body.smtp_username,
            smtp_password: body.smtp_password,
            smtp_encryption: body.smtp_encryption,
            from_email: body.from_email,
            from_name: body.from_name,
            reply_to_email: body.reply_to_email,
            bcc_email: body.bcc_email,
            is_active: body.is_active,
        },
    )
    .await?;

    let resp = EmailSettingsResponse::from(settings.clone());
    let new_vals = serde_json::to_string(&resp).ok();
    AuditService::log(
        &state.db,
        Some(&claims.sub),
        "update",
        "email_settings",
        Some(&settings.id),
        None,
        new_vals.as_deref(),
    )
    .await?;

    Ok(Json(resp))
}

#[utoipa::path(
    post, path = "/api/v1/settings/email/test",
    request_body = TestEmailRequest,
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn send_test_email(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<TestEmailRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    if claims.role != UserRole::Admin {
        return Err(AppError::Forbidden("Admin access required".to_string()));
    }

    let to = EmailService::send_test_email(&state.db, body.to_email.as_deref(), body.own).await?;

    AuditService::log(
        &state.db,
        Some(&claims.sub),
        "test_email",
        "email_settings",
        None,
        None,
        None,
    )
    .await?;

    Ok(Json(serde_json::json!({ "message": "Test email sent", "to": to })))
}
