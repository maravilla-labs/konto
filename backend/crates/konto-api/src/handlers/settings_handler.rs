use sea_orm::{DbErr, TransactionTrait};
use axum::extract::{Multipart, State};
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::books_service;
use konto_core::services::public_files;
use konto_core::services::settings_service::{GermanCompany, SettingsService};

use crate::middleware::upload::image_extension;
use crate::dto::settings::{CompanySettingsResponse, LockBooksRequest, UpdateCompanySettingsRequest};
use crate::state::AppState;

#[utoipa::path(
    get, path = "/api/v1/settings",
    responses((status = 200, body = CompanySettingsResponse)),
    security(("bearer" = []))
)]
pub async fn get_settings(
    State(state): State<AppState>,
) -> Result<Json<CompanySettingsResponse>, AppError> {
    let settings = SettingsService::get_or_create(&state.db).await?;
    Ok(Json(CompanySettingsResponse::from(settings)))
}

#[utoipa::path(
    put, path = "/api/v1/settings",
    request_body = UpdateCompanySettingsRequest,
    responses((status = 200, body = CompanySettingsResponse)),
    security(("bearer" = []))
)]
pub async fn update_settings(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<UpdateCompanySettingsRequest>,
) -> Result<Json<CompanySettingsResponse>, AppError> {
    // The settings and their entry in the audit log are saved together or not at all.
    SettingsService::get_or_create(&state.db).await?;
    let database = |e: DbErr| AppError::Database(e.to_string());
    let txn = state.db.begin().await.map_err(database)?;
    let mut settings = SettingsService::update(
        &txn,
        &body.legal_name,
        body.trade_name,
        &body.street,
        &body.postal_code,
        &body.city,
        &body.country,
        body.email,
        body.phone,
        body.website,
        body.vat_number,
        &body.vat_method,
        body.flat_rate_percentage,
        body.register_number,
        body.default_currency_id,
        body.date_format,
        body.number_format,
        body.ui_language,
        body.fiscal_year_start_month,
        body.tax_id_label,
        body.audit_optout,
        body.project_number_auto,
        body.project_number_prefix,
        body.project_number_restart_yearly,
        body.project_number_start,
        body.project_number_min_length,
        body.customer_number_auto,
        body.customer_number_prefix,
        body.customer_number_restart_yearly,
        body.customer_number_start,
        body.customer_number_min_length,
        body.employee_number_auto,
        body.employee_number_prefix,
        body.employee_number_restart_yearly,
        body.employee_number_start,
        body.employee_number_min_length,
        body.eur_payment_code,
        GermanCompany {
            tax_number: body.tax_number,
            registered_seat: body.registered_seat,
            register_court: body.register_court,
            managing_directors: body.managing_directors,
            supervisory_chair: body.supervisory_chair,
            vat_on_payment: body.vat_on_payment,
        },
    )
    .await?;
    if let Some(method) = &body.exchange_rate_method {
        settings = SettingsService::set_exchange_rate_method(&txn, settings, method).await?;
    }

    let resp = CompanySettingsResponse::from(settings.clone());
    let new_vals = serde_json::to_string(&resp).ok();
    AuditService::log(
        &txn, Some(&claims.sub), "update", "company_settings",
        Some(&settings.id), None, new_vals.as_deref(),
    )
    .await?;

    txn.commit().await.map_err(database)?;

    Ok(Json(resp))
}

#[utoipa::path(
    post, path = "/api/v1/settings/logo",
    responses((status = 200, body = CompanySettingsResponse)),
    security(("bearer" = []))
)]
pub async fn upload_logo(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    mut multipart: Multipart,
) -> Result<Json<CompanySettingsResponse>, AppError> {
    let field = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read multipart: {e}")))?
        .ok_or_else(|| AppError::BadRequest("No file uploaded".to_string()))?;

    let file_name = field
        .file_name()
        .map(|s| s.to_string())
        .unwrap_or_else(|| "logo.png".to_string());

    let data = field
        .bytes()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read file data: {e}")))?;

    let ext = image_extension(&file_name, &data)?;
    let stored_name = format!("logo.{ext}");
    public_files::write(&stored_name, &data)
        .map_err(|e| AppError::Internal(format!("Failed to save file: {e}")))?;

    let logo_url = format!("/uploads/{stored_name}");
    let settings = SettingsService::update_logo_url(&state.db, Some(logo_url)).await?;

    let resp = CompanySettingsResponse::from(settings.clone());
    AuditService::log(
        &state.db, Some(&claims.sub), "upload_logo", "company_settings",
        Some(&settings.id), None, serde_json::to_string(&resp).ok().as_deref(),
    )
    .await?;

    Ok(Json(resp))
}

/// Locks German books up to a day, usually after the VAT return for it.
#[utoipa::path(
    post, path = "/api/v1/settings/books-lock",
    request_body = LockBooksRequest,
    responses((status = 200, body = CompanySettingsResponse)),
    security(("bearer" = []))
)]
pub async fn lock_books(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<LockBooksRequest>,
) -> Result<Json<CompanySettingsResponse>, AppError> {
    let settings = books_service::lock(&state.db, body.until).await?;
    AuditService::log(
        &state.db, Some(&claims.sub), "lock_books", "company_settings",
        Some(&settings.id), None, Some(&format!("{{\"until\":\"{}\"}}", body.until)),
    )
    .await?;
    Ok(Json(CompanySettingsResponse::from(settings)))
}
