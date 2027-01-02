use crate::services::read_only;
use chrono::Utc;
use konto_common::error::AppError;
use konto_db::entities::company_setting;
use konto_db::repository::settings_repo::SettingsRepo;
use rust_decimal::Decimal;
use konto_db::entities::invoice;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use sea_orm::{ActiveValue, ConnectionTrait, TryIntoModel, TransactionTrait, DatabaseConnection, Set};
use uuid::Uuid;

use super::chart_service::ChartKind;
use super::currency_service::CurrencyService;
use super::exchange_rate_service::ExchangeRateService;
use super::language::normalize_or_default;

pub struct SettingsService;

/// What only a company in Germany enters. `None` keeps a value, empty removes it.
#[derive(Debug, Default)]
pub struct GermanCompany {
    pub tax_number: Option<String>,
    pub registered_seat: Option<String>,
    pub register_court: Option<String>,
    pub managing_directors: Option<String>,
    pub supervisory_chair: Option<String>,
    pub vat_on_payment: Option<bool>,
}

impl GermanCompany {
    fn apply(self, model: &mut company_setting::ActiveModel) {
        let set = |field: &mut ActiveValue<Option<String>>, value: Option<String>| {
            if let Some(value) = value {
                *field = Set(Some(value.trim().to_string()).filter(|v| !v.is_empty()));
            }
        };
        if let Some(on_payment) = self.vat_on_payment {
            model.vat_on_payment = Set(on_payment);
        }
        set(&mut model.tax_number, self.tax_number);
        set(&mut model.registered_seat, self.registered_seat);
        set(&mut model.register_court, self.register_court);
        set(&mut model.managing_directors, self.managing_directors);
        set(&mut model.supervisory_chair, self.supervisory_chair);
    }
}

/// Between VAT due when invoiced and when paid, an invoice still open would be
/// declared twice or not at all.
async fn ensure_nothing_open<C: ConnectionTrait>(db: &C) -> Result<(), AppError> {
    let open: Vec<_> = invoice::Entity::find()
        .filter(invoice::Column::Status.is_in(["sent", "overdue", "partial"]))
        .order_by_asc(invoice::Column::InvoiceNumber)
        .all(db)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .into_iter()
        .filter_map(|i| i.invoice_number)
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    Err(AppError::Refused {
        code: "vat_open_invoices",
        message: format!("These invoices are still open: {}. Change when VAT is due once they are paid or cancelled.", open.join(", ")),
    })
}

/// The net tax rate method exists only in Switzerland.
pub(super) fn check_german_vat(chart: ChartKind, vat_method: &str) -> Result<(), AppError> {
    if chart.is_german() && vat_method == "flat_rate" {
        return Err(AppError::Validation("The net tax rate method is only for Swiss books".into()));
    }
    Ok(())
}

impl SettingsService {
    /// Returns the singleton company settings, or creates a default row if none exists.
    pub async fn get_or_create(
        db: &DatabaseConnection,
    ) -> Result<company_setting::Model, AppError> {
        if let Some(s) = SettingsRepo::find(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
        {
            return Ok(s);
        }

        let now = Utc::now().naive_utc();
        let model = company_setting::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            legal_name: Set(String::new()),
            trade_name: Set(None),
            street: Set(String::new()),
            postal_code: Set(String::new()),
            city: Set(String::new()),
            country: Set("CH".to_string()),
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
            vat_method: Set("effective".to_string()),
            flat_rate_percentage: Set(None),
            register_number: Set(None),
            logo_url: Set(None),
            default_currency_id: Set(Some(ExchangeRateService::base_currency(db).await?.id)),
            date_format: Set("dd.MM.yyyy".to_string()),
            number_format: Set("ch".to_string()),
            ui_language: Set("en".to_string()),
            fiscal_year_start_month: Set(1),
            tax_id_label: Set("UID/MWST".to_string()),
            jurisdiction: Set("CH".to_string()),
            chart: Set(ChartKind::Swiss.as_str().to_string()),
            legal_entity_type: Set(Some("GmbH".to_string())),
            audit_optout: Set(true),
            automatic_reminders: Set(None),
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

        if read_only::is_on() {
            return model.try_into_model().map_err(|e| AppError::Database(e.to_string()));
        }
        SettingsRepo::create(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update<C: ConnectionTrait + TransactionTrait>(
        db: &C,
        legal_name: &str,
        trade_name: Option<String>,
        street: &str,
        postal_code: &str,
        city: &str,
        country: &str,
        email: Option<String>,
        phone: Option<String>,
        website: Option<String>,
        vat_number: Option<String>,
        vat_method: &str,
        flat_rate_percentage: Option<Decimal>,
        register_number: Option<String>,
        default_currency_id: Option<String>,
        date_format: Option<String>,
        number_format: Option<String>,
        ui_language: Option<String>,
        fiscal_year_start_month: Option<i32>,
        tax_id_label: Option<String>,
        audit_optout: Option<bool>,
        project_number_auto: Option<bool>,
        project_number_prefix: Option<String>,
        project_number_restart_yearly: Option<bool>,
        project_number_start: Option<i32>,
        project_number_min_length: Option<i32>,
        customer_number_auto: Option<bool>,
        customer_number_prefix: Option<String>,
        customer_number_restart_yearly: Option<bool>,
        customer_number_start: Option<i32>,
        customer_number_min_length: Option<i32>,
        employee_number_auto: Option<bool>,
        employee_number_prefix: Option<String>,
        employee_number_restart_yearly: Option<bool>,
        employee_number_start: Option<i32>,
        employee_number_min_length: Option<i32>,
        eur_payment_code: Option<String>,
        german: GermanCompany,
    ) -> Result<company_setting::Model, AppError> {
        check_vat_method(vat_method, flat_rate_percentage)?;
        // Everything is checked before anything is written.
        if let Some(code) = eur_payment_code.as_deref() {
            if !matches!(code, "swiss_qr" | "girocode") {
                return Err(AppError::Validation(format!("Unknown payment code '{code}'")));
            }
        }
        let existing = SettingsRepo::find(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Company settings not configured".into()))?;
        check_german_vat(ChartKind::parse(&existing.chart).unwrap_or(ChartKind::Swiss), vat_method)?;
        if german.vat_on_payment.is_some_and(|wanted| wanted != existing.vat_on_payment) {
            ensure_nothing_open(db).await?;
        }
        let now = Utc::now().naive_utc();

        let mut model: company_setting::ActiveModel = existing.into();
        model.legal_name = Set(legal_name.to_string());
        model.trade_name = Set(trade_name);
        model.street = Set(street.to_string());
        model.postal_code = Set(postal_code.to_string());
        model.city = Set(city.to_string());
        model.country = Set(super::country::code(country));
        model.email = Set(email);
        model.phone = Set(phone);
        model.website = Set(website);
        model.vat_number = Set(vat_number);
        model.vat_method = Set(vat_method.to_string());
        model.flat_rate_percentage = Set(flat_rate_percentage);
        model.register_number = Set(register_number);
        if let Some(cid) = default_currency_id.filter(|c| !c.is_empty()) {
            CurrencyService::set_ledger_currency(db, &cid).await?;
            model.default_currency_id = Set(Some(cid));
        }
        if let Some(df) = date_format {
            model.date_format = Set(df);
        }
        if let Some(nf) = number_format {
            model.number_format = Set(nf);
        }
        if let Some(lang) = ui_language {
            model.ui_language = Set(normalize_or_default(Some(&lang), "en"));
        }
        if let Some(fy) = fiscal_year_start_month {
            model.fiscal_year_start_month = Set(fy);
        }
        if let Some(tl) = tax_id_label {
            model.tax_id_label = Set(tl);
        }
        if let Some(ao) = audit_optout {
            model.audit_optout = Set(ao);
        }
        if let Some(v) = project_number_auto { model.project_number_auto = Set(v); }
        if let Some(v) = project_number_prefix { model.project_number_prefix = Set(v); }
        if let Some(v) = project_number_restart_yearly { model.project_number_restart_yearly = Set(v); }
        if let Some(v) = project_number_start { model.project_number_start = Set(v); }
        if let Some(v) = project_number_min_length { model.project_number_min_length = Set(v); }
        if let Some(v) = customer_number_auto { model.customer_number_auto = Set(v); }
        if let Some(v) = customer_number_prefix { model.customer_number_prefix = Set(v); }
        if let Some(v) = customer_number_restart_yearly { model.customer_number_restart_yearly = Set(v); }
        if let Some(v) = customer_number_start { model.customer_number_start = Set(v); }
        if let Some(v) = customer_number_min_length { model.customer_number_min_length = Set(v); }
        if let Some(v) = employee_number_auto { model.employee_number_auto = Set(v); }
        if let Some(v) = employee_number_prefix { model.employee_number_prefix = Set(v); }
        if let Some(v) = employee_number_restart_yearly { model.employee_number_restart_yearly = Set(v); }
        if let Some(v) = employee_number_start { model.employee_number_start = Set(v); }
        if let Some(v) = employee_number_min_length { model.employee_number_min_length = Set(v); }
        if let Some(code) = eur_payment_code {
            model.eur_payment_code = Set(code);
        }
        german.apply(&mut model);
        model.updated_at = Set(now);

        SettingsRepo::update(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn set_automatic_reminders(db: &DatabaseConnection, automatic: bool) -> Result<(), AppError> {
        let mut model: company_setting::ActiveModel = Self::get_or_create(db).await?.into();
        model.automatic_reminders = Set(Some(automatic));
        model.updated_at = Set(Utc::now().naive_utc());
        SettingsRepo::update(db, model).await.map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// `daily` or `monthly`. Art. 45 MWSTV: keep it for at least a tax period.
    pub async fn set_exchange_rate_method(
        db: &impl ConnectionTrait,
        settings: company_setting::Model,
        method: &str,
    ) -> Result<company_setting::Model, AppError> {
        if !matches!(method, "daily" | "monthly") {
            return Err(AppError::Validation("The exchange rate method is daily or monthly".into()));
        }
        let mut model: company_setting::ActiveModel = settings.into();
        model.exchange_rate_method = Set(Some(method.to_string()));
        model.updated_at = Set(Utc::now().naive_utc());
        SettingsRepo::update(db, model).await.map_err(|e| AppError::Database(e.to_string()))
    }

    pub async fn update_logo_url(
        db: &DatabaseConnection,
        logo_url: Option<String>,
    ) -> Result<company_setting::Model, AppError> {
        let existing = Self::get_or_create(db).await?;
        let now = Utc::now().naive_utc();

        let mut model: company_setting::ActiveModel = existing.into();
        model.logo_url = Set(logo_url);
        model.updated_at = Set(now);

        SettingsRepo::update(db, model)
            .await
            .map_err(|e| AppError::Database(e.to_string()))
    }
}

/// The net tax rate method needs the rate approved by the tax office: without
/// one the VAT report would calculate as if the effective method applied.
pub(super) fn check_vat_method(method: &str, rate: Option<Decimal>) -> Result<(), AppError> {
    match method {
        "effective" | "exempt" => Ok(()),
        "flat_rate" if rate.is_some_and(|r| r > Decimal::ZERO && r <= Decimal::TEN) => Ok(()),
        "flat_rate" => Err(AppError::Validation(
            "The net tax rate method needs the approved rate, above 0 and up to 10 percent".into(),
        )),
        _ => Err(AppError::Validation(format!("Unknown VAT method: {method}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_tax_rate_method_needs_a_rate() {
        assert!(check_vat_method("effective", None).is_ok());
        assert!(check_vat_method("exempt", None).is_ok(), "offered by the setup");
        assert!(check_vat_method("flat_rate", Some(Decimal::new(62, 1))).is_ok());
        for (method, rate) in [("flat_rate", None), ("flat_rate", Some(Decimal::ZERO)), ("other", None)] {
            assert!(check_vat_method(method, rate).is_err());
        }
    }
}
