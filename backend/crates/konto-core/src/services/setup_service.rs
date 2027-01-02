use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::{company_setting, user};
use konto_db::repository::settings_repo::SettingsRepo;
use konto_db::repository::user_repo::UserRepo;
use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, Set};
use uuid::Uuid;

use crate::auth::jwt::JwtService;
use crate::auth::password;
use crate::services::language::normalize_or_default;
use konto_common::enums::UserRole;

use super::chart_service::{ChartKind, ChartService};
use super::currency_service::CurrencyService;
use super::exchange_rate_service::ExchangeRateService;
use super::setup_fiscal_year;

pub struct SetupService;

pub struct SetupResult {
    pub access_token: String,
    pub refresh_token: String,
}

pub struct SetupInput {
    pub admin_email: String,
    pub admin_password: String,
    pub admin_full_name: String,
    pub admin_language: String,
    pub company: CompanyInput,
}

/// What the setup asks about the company.
#[derive(Default)]
pub struct CompanyInput {
    pub legal_name: String,
    pub trade_name: Option<String>,
    pub street: Option<String>,
    pub postal_code: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub legal_entity_type: Option<String>,
    pub default_currency: Option<String>,
    /// Chart of accounts, see `ChartKind`. Without it the present one stays.
    pub chart: Option<String>,
    pub vat_method: Option<String>,
    pub flat_rate_percentage: Option<f64>,
    pub date_format: Option<String>,
    pub fiscal_year_start_month: Option<i32>,
    pub automatic_reminders: Option<bool>,
}

impl SetupService {
    /// Returns true if no users exist (first-run state).
    pub async fn is_setup_needed(db: &DatabaseConnection) -> Result<bool, AppError> {
        let users = UserRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(users.is_empty())
    }

    /// Returns branding info if company settings exist, None otherwise.
    pub async fn get_branding(
        db: &DatabaseConnection,
    ) -> Result<Option<(String, Option<String>, Option<String>)>, AppError> {
        let settings = SettingsRepo::find(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        match settings {
            Some(s) if !s.legal_name.is_empty() => {
                Ok(Some((s.legal_name, s.trade_name, s.logo_url)))
            }
            _ => Ok(None),
        }
    }

    /// Creates admin user, company settings, and initial fiscal year.
    /// Returns JWT tokens for auto-login. Returns 409 if users already exist.
    /// The user creation relies on the email UNIQUE constraint as a final guard
    /// against race conditions.
    pub async fn complete_setup(
        db: &DatabaseConnection,
        jwt: &JwtService,
        input: SetupInput,
    ) -> Result<SetupResult, AppError> {
        // Guard: reject if any user already exists
        if !Self::is_setup_needed(db).await? {
            return Err(AppError::Conflict("Setup already completed".to_string()));
        }

        // Validate input
        if input.admin_email.trim().is_empty() || !input.admin_email.contains('@') {
            return Err(AppError::Validation("Valid email is required".to_string()));
        }
        if input.admin_password.len() < 8 {
            return Err(AppError::Validation(
                "Password must be at least 8 characters".to_string(),
            ));
        }
        let flat_rate = check_company(&input.company)?;

        let now = Utc::now().naive_utc();
        let language = normalize_or_default(Some(&input.admin_language), "en");

        // 1. Create admin user (UNIQUE email constraint prevents duplicates)
        let pw_hash = password::hash_password(&input.admin_password)?;
        let user_id = Uuid::new_v4().to_string();
        let admin_email = input.admin_email.trim().to_lowercase();
        let admin = user::ActiveModel {
            id: Set(user_id.clone()),
            email: Set(admin_email.clone()),
            password_hash: Set(pw_hash),
            full_name: Set(input.admin_full_name),
            language: Set(language.clone()),
            avatar_url: Set(None),
            role_id: Set("role-admin".to_string()),
            is_active: Set(true),
            employee_id: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        };
        UserRepo::create(db, admin).await.map_err(|e| {
            let msg = e.to_string();
            if msg.contains("UNIQUE") || msg.contains("unique") || msg.contains("duplicate") {
                AppError::Conflict("Setup already completed".to_string())
            } else {
                AppError::Database(msg)
            }
        })?;

        // Re-check: if more than 1 user exists, another setup raced us
        let all_users = UserRepo::find_all(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        if all_users.len() > 1 {
            return Err(AppError::Conflict("Setup already completed".to_string()));
        }

        Self::save_company(db, input.company, flat_rate, language).await?;

        // Generate JWT tokens
        let access_token =
            jwt.create_access_token(&user_id, &admin_email, UserRole::Admin)?;
        let refresh_token =
            jwt.create_refresh_token(&user_id, &admin_email, UserRole::Admin)?;

        tracing::info!(admin_email = %admin_email, action = "setup_completed", "Initial setup completed");

        Ok(SetupResult {
            access_token,
            refresh_token,
        })
    }

    /// The same questions for books whose administrator already exists, because
    /// somebody else created them.
    pub async fn configure_company(
        db: &DatabaseConnection,
        input: CompanyInput,
        language: &str,
    ) -> Result<(), AppError> {
        let flat_rate = check_company(&input)?;
        Self::save_company(db, input, flat_rate, normalize_or_default(Some(language), "en")).await
    }

    async fn save_company(
        db: &DatabaseConnection,
        input: CompanyInput,
        flat_rate: Option<Decimal>,
        language: String,
    ) -> Result<(), AppError> {
        let now = Utc::now().naive_utc();
        let chart = chart_of(&input)?;
        let vat_method = input.vat_method.unwrap_or_else(|| "effective".to_string());
        let country = input.country.map_or_else(|| "CH".to_string(), |c| super::country::code(&c));
        let date_format = input
            .date_format
            .unwrap_or_else(|| "dd.MM.yyyy".to_string());
        let fy_start = input.fiscal_year_start_month.unwrap_or(1);

        if let Some(chart) = chart {
            ChartService::can_install(db, chart).await?;
        }
        if let Some(id) = input.default_currency.as_deref().filter(|c| !c.is_empty()) {
            CurrencyService::set_ledger_currency(db, id).await?;
        }
        let currency = ExchangeRateService::base_currency(db).await?.id;
        let existing = SettingsRepo::find(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        if let Some(existing) = existing {
            // Update existing settings
            let mut model: company_setting::ActiveModel = existing.into();
            model.legal_name = Set(input.legal_name);
            model.trade_name = Set(input.trade_name);
            model.street = Set(input.street.unwrap_or_default());
            model.postal_code = Set(input.postal_code.unwrap_or_default());
            model.city = Set(input.city.unwrap_or_default());
            model.country = Set(country.clone());
            model.jurisdiction = Set(country);
            if input.automatic_reminders.is_some() {
                model.automatic_reminders = Set(input.automatic_reminders);
            }
            model.vat_method = Set(vat_method);
            model.flat_rate_percentage = Set(flat_rate);
            model.date_format = Set(date_format);
            model.fiscal_year_start_month = Set(fy_start);
            model.ui_language = Set(language);
            if let Some(le) = input.legal_entity_type {
                model.legal_entity_type = Set(Some(le));
            }
            model.default_currency_id = Set(Some(currency));
            model.updated_at = Set(now);
            SettingsRepo::update(db, model)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
        } else {
            // Create new settings
            let model = company_setting::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                legal_name: Set(input.legal_name),
                trade_name: Set(input.trade_name),
                street: Set(input.street.unwrap_or_default()),
                postal_code: Set(input.postal_code.unwrap_or_default()),
                city: Set(input.city.unwrap_or_default()),
                country: Set(country.clone()),
                email: Set(None),
                phone: Set(None),
                website: Set(None),
                vat_number: Set(None),
                tax_number: Set(None),
            registered_seat: Set(None),
            register_court: Set(None),
            managing_directors: Set(None),
            supervisory_chair: Set(None),
            books_locked_until: Set(None),
            vat_on_payment: Set(false),
                vat_method: Set(vat_method),
                flat_rate_percentage: Set(flat_rate),
                register_number: Set(None),
                logo_url: Set(None),
                default_currency_id: Set(Some(currency)),
                date_format: Set(date_format),
                number_format: Set("ch".to_string()),
                ui_language: Set(language),
                fiscal_year_start_month: Set(fy_start),
                tax_id_label: Set("UID/MWST".to_string()),
                jurisdiction: Set(country),
                chart: Set(ChartKind::Swiss.as_str().to_string()),
                legal_entity_type: Set(input.legal_entity_type),
                audit_optout: Set(true),
                automatic_reminders: Set(input.automatic_reminders),
                exchange_rate_method: Set(None),
                eur_payment_code: Set("swiss_qr".to_string()),
                project_number_auto: Set(false),
                project_number_prefix: Set("P-".to_string()),
                project_number_restart_yearly: Set(false),
                project_number_start: Set(1),
                project_number_min_length: Set(3),
                customer_number_auto: Set(false),
                customer_number_prefix: Set("K-".to_string()),
                customer_number_restart_yearly: Set(false),
                customer_number_start: Set(1),
                customer_number_min_length: Set(6),
                employee_number_auto: Set(false),
                employee_number_prefix: Set("M-".to_string()),
                employee_number_restart_yearly: Set(false),
                employee_number_start: Set(1),
                employee_number_min_length: Set(3),
                created_at: Set(now),
                updated_at: Set(now),
            };
            SettingsRepo::create(db, model)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        if let Some(chart) = chart {
            ChartService::install(db, chart).await?;
        }
        setup_fiscal_year::ensure(db, fy_start as u32).await
    }
}

fn chart_of(input: &CompanyInput) -> Result<Option<ChartKind>, AppError> {
    let Some(text) = input.chart.as_deref().filter(|c| !c.is_empty()) else { return Ok(None) };
    let unknown = || AppError::Validation(format!("Unknown chart of accounts '{text}'"));
    ChartKind::parse(text).map(Some).ok_or_else(unknown)
}

/// Everything is checked before anything is saved. Returns the net tax rate.
fn check_company(input: &CompanyInput) -> Result<Option<Decimal>, AppError> {
    if input.legal_name.trim().is_empty() {
        return Err(AppError::Validation("Company legal name is required".to_string()));
    }
    if !(1..=12).contains(&input.fiscal_year_start_month.unwrap_or(1)) {
        return Err(AppError::Validation("The fiscal year starts in a month from 1 to 12".to_string()));
    }
    let vat_method = input.vat_method.as_deref().unwrap_or("effective");
    if let Some(chart) = chart_of(input)? {
        super::settings_service::check_german_vat(chart, vat_method)?;
    }
    let flat_rate = input.flat_rate_percentage.and_then(Decimal::from_f64);
    super::settings_service::check_vat_method(vat_method, flat_rate)?;
    Ok(flat_rate)
}
