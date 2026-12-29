//! First setup: the VAT method is checked before anything is saved.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use konto_core::auth::jwt::JwtService;
use konto_core::services::settings_service::SettingsService;
use konto_core::services::setup_service::{SetupInput, SetupService};
use konto_migration::Migrator;
use sea_orm::{ConnectOptions, Database};
use sea_orm_migration::MigratorTrait;

fn input(method: &str, rate: Option<f64>) -> SetupInput {
    SetupInput {
        admin_email: "admin@example.com".into(),
        admin_password: "Test-Pass-123".into(),
        admin_full_name: "Muster GmbH".into(),
        admin_language: "Muster GmbH".into(),
        legal_name: "Muster GmbH".into(),
        trade_name: None,
        street: None,
        postal_code: None,
        city: None,
        country: None,
        legal_entity_type: None,
        default_currency: None,
        vat_method: Some(method.into()),
        flat_rate_percentage: rate,
        date_format: None,
        fiscal_year_start_month: None,
    }
}

#[tokio::test]
async fn a_missing_rate_is_refused_and_setup_can_be_repeated() {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    let jwt = JwtService::new("test", 60, 60);

    assert!(SetupService::complete_setup(&db, &jwt, input("flat_rate", None)).await.is_err());
    assert!(SetupService::is_setup_needed(&db).await.unwrap(), "no half-finished setup");

    SetupService::complete_setup(&db, &jwt, input("flat_rate", Some(5.3))).await.map(|_| ()).unwrap();
    let saved = SettingsService::get_or_create(&db).await.unwrap();
    assert_eq!(saved.vat_method, "flat_rate");
    assert_eq!(saved.flat_rate_percentage.unwrap().to_string(), "5.3");
}
