use konto_common::error::AppError;
use konto_db::entities::{company_setting, contact};
use konto_db::repository::vat_rate_repo::VatRateRepo;
use sea_orm::{DatabaseConnection, DbErr, EntityTrait};

use super::chart_service::ChartKind;

const EU_COUNTRIES: &[&str] = &[
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR",
    "DE", "GR", "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL",
    "PL", "PT", "RO", "SK", "SI", "ES", "SE",
];

/// The Swiss standard rate as seeded.
const SWISS_STANDARD: &str = "vat-81";

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

pub struct VatResolutionService;

impl VatResolutionService {
    /// Resolve the effective VAT mode for a contact.
    /// If vat_mode is not "auto", return it directly.
    /// Otherwise auto-detect from the country: the company's own → normal,
    /// EU → reverse_charge, other → export_exempt. A German company treats an EU
    /// customer without a VAT ID like one at home.
    pub fn resolve_vat_mode(contact: &contact::Model, chart: ChartKind) -> String {
        if contact.vat_mode != "auto" {
            return contact.vat_mode.clone();
        }

        let country = super::country::code(contact.country.as_deref().unwrap_or_default());

        let home = if chart.is_german() { "DE" } else { "CH" };
        let consumer = chart.is_german()
            && contact.vat_number.as_deref().unwrap_or_default().trim().is_empty();

        if country == home || country.is_empty() || (consumer && EU_COUNTRIES.contains(&country.as_str())) {
            "normal".to_string()
        } else if EU_COUNTRIES.contains(&country.as_str()) {
            "reverse_charge".to_string()
        } else {
            "export_exempt".to_string()
        }
    }

    /// The rate for lines Konto writes itself, such as logged time: the chosen
    /// one, else the usual one for a sale to this customer. Swiss books use the
    /// standard rate for customers at home unless the company charges no VAT.
    pub async fn sales_rate(
        db: &DatabaseConnection,
        contact_id: &str,
        chosen: Option<&str>,
    ) -> Result<Option<String>, AppError> {
        if let Some(id) = chosen.filter(|id| !id.is_empty()) {
            let rate = VatRateRepo::find_by_id(db, id).await.map_err(db_err)?;
            return match rate.filter(|r| r.is_active && r.vat_type == "output") {
                Some(rate) => Ok(Some(rate.id)),
                None => Err(AppError::Validation("This VAT rate cannot be used on an invoice".into())),
            };
        }
        let contact = contact::Entity::find_by_id(contact_id).one(db).await.map_err(db_err)?;
        let contact = contact.ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
        let chart = ChartKind::of(db).await?;
        let mode = Self::resolve_vat_mode(&contact, chart);
        if let Some(id) = Self::default_vat_rate_for_mode(db, &mode).await? {
            return Ok(Some(id));
        }
        let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
        let charges_vat = settings.is_none_or(|s| s.vat_method != "exempt");
        if chart.is_german() || mode != "normal" || !charges_vat {
            return Ok(None);
        }
        let standard = VatRateRepo::find_by_id(db, SWISS_STANDARD).await.map_err(db_err)?;
        Ok(standard.filter(|r| r.is_active).map(|r| r.id))
    }

    /// Return the default VAT rate ID for a resolved mode.
    /// - "reverse_charge" → vat-rc0
    /// - "export_exempt" → vat-ex0
    /// - "normal" → None in Swiss books (use standard rates); in German books 19 %,
    ///   or the small business code for a small business
    pub async fn default_vat_rate_for_mode(
        db: &DatabaseConnection,
        mode: &str,
    ) -> Result<Option<String>, AppError> {
        let settings = company_setting::Entity::find()
            .one(db)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let german = settings
            .as_ref()
            .is_some_and(|s| ChartKind::parse(&s.chart).is_some_and(ChartKind::is_german));
        let small = settings.is_some_and(|s| s.vat_method == "exempt");

        let rate_id = match mode {
            _ if german && small => Some("vat-de-ku"),
            "normal" if german => Some("vat-de19"),
            "reverse_charge" => Some("vat-rc0"),
            "export_exempt" => Some("vat-ex0"),
            _ => None,
        };

        if let Some(id) = rate_id {
            // Verify the rate exists and is in use
            let exists = VatRateRepo::find_by_id(db, id)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
            if exists.is_some_and(|rate| rate.is_active) {
                Ok(Some(id.to_string()))
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        }
    }
}
