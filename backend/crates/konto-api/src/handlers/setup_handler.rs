use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::settings_service::SettingsService;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_core::services::user_service::UserService;

use crate::dto::setup::{
    BrandingResponse, CompanyRequest, SetupCompleteRequest, SetupCompleteResponse, SetupStatusResponse,
};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/v1/setup/status",
    responses((status = 200, body = SetupStatusResponse)),
    tag = "setup"
)]
pub async fn setup_status(
    State(state): State<AppState>,
) -> Result<Json<SetupStatusResponse>, AppError> {
    let needed = SetupService::is_setup_needed(&state.db).await?;
    Ok(Json(SetupStatusResponse {
        setup_needed: needed,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/setup/complete",
    request_body = SetupCompleteRequest,
    responses(
        (status = 200, body = SetupCompleteResponse),
        (status = 409, description = "Setup already completed")
    ),
    tag = "setup"
)]
pub async fn setup_complete(
    State(state): State<AppState>,
    Json(body): Json<SetupCompleteRequest>,
) -> Result<Json<SetupCompleteResponse>, AppError> {
    state.setup_limiter.check("setup").await?;

    let input = SetupInput {
        admin_email: body.admin_email,
        admin_password: body.admin_password,
        admin_full_name: body.admin_full_name,
        admin_language: body.admin_language,
        company: company(body.company),
    };

    let result = SetupService::complete_setup(&state.db, &state.jwt, input).await?;

    Ok(Json(SetupCompleteResponse {
        access_token: result.access_token,
        refresh_token: result.refresh_token,
        token_type: "Bearer".to_string(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/setup/branding",
    responses((status = 200, body = BrandingResponse)),
    tag = "setup"
)]
pub async fn get_branding(
    State(state): State<AppState>,
) -> Result<Json<BrandingResponse>, AppError> {
    let branding = SetupService::get_branding(&state.db).await?;

    match branding {
        Some((legal_name, trade_name, logo_url)) => Ok(Json(BrandingResponse {
            legal_name: Some(legal_name),
            trade_name,
            logo_url,
        })),
        None => Ok(Json(BrandingResponse {
            legal_name: None,
            trade_name: None,
            logo_url: None,
        })),
    }
}

/// The questions about the company, for an administrator who did not create
/// these books in the setup.
#[utoipa::path(
    put,
    path = "/api/v1/setup/company",
    request_body = CompanyRequest,
    responses((status = 204)),
    security(("bearer" = [])),
    tag = "setup"
)]
pub async fn configure_company(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CompanyRequest>,
) -> Result<StatusCode, AppError> {
    let settings = SettingsService::get_or_create(&state.db).await?;
    let language = UserService::language_of(&state.db, &claims.sub).await.unwrap_or_default();
    SetupService::configure_company(&state.db, company(body), &language).await?;
    AuditService::log(&state.db, Some(&claims.sub), "setup", "company_settings", Some(&settings.id), None, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn company(c: CompanyRequest) -> CompanyInput {
    CompanyInput {
        legal_name: c.legal_name,
        trade_name: c.trade_name,
        street: c.street,
        postal_code: c.postal_code,
        city: c.city,
        country: c.country,
        legal_entity_type: c.legal_entity_type,
        default_currency: c.default_currency,
        chart: c.chart,
        vat_method: c.vat_method,
        flat_rate_percentage: c.flat_rate_percentage,
        date_format: c.date_format,
        fiscal_year_start_month: c.fiscal_year_start_month,
        automatic_reminders: c.automatic_reminders,
    }
}
