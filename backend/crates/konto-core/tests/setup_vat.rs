//! First setup: the VAT method is checked before anything is saved.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::Datelike;
use konto_core::auth::jwt::JwtService;
use konto_core::services::settings_service::SettingsService;
use konto_core::services::setup_service::{CompanyInput, SetupInput, SetupService};
use konto_core::services::vat_resolution_service::VatResolutionService;
use konto_db::entities::{fiscal_period, fiscal_year};
use konto_migration::Migrator;
use sea_orm::{ConnectOptions, ConnectionTrait, Database, EntityTrait};
use sea_orm_migration::MigratorTrait;

fn input(method: &str, rate: Option<f64>) -> SetupInput {
    SetupInput {
        admin_email: "admin@example.com".into(),
        admin_password: "Test-Pass-123".into(),
        admin_full_name: "Muster GmbH".into(),
        admin_language: "Muster GmbH".into(),
        company: CompanyInput {
            legal_name: "Muster GmbH".into(),
            vat_method: Some(method.into()),
            flat_rate_percentage: rate,
            ..Default::default()
        },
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

#[tokio::test]
async fn an_administrator_can_answer_the_questions_later() {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    let jwt = JwtService::new("test", 60, 60);
    SetupService::complete_setup(&db, &jwt, input("effective", None)).await.map(|_| ()).unwrap();
    let saved = SettingsService::get_or_create(&db).await.unwrap();
    assert_eq!(saved.automatic_reminders, None, "nobody was asked");

    let company = CompanyInput {
        legal_name: "Beispiel GmbH".into(),
        city: Some("Berlin".into()),
        country: Some("DE".into()),
        fiscal_year_start_month: Some(7),
        automatic_reminders: Some(false),
        ..Default::default()
    };
    SetupService::configure_company(&db, company, "de").await.unwrap();
    let saved = SettingsService::get_or_create(&db).await.unwrap();
    assert_eq!((saved.legal_name.as_str(), saved.city.as_str()), ("Beispiel GmbH", "Berlin"));
    assert_eq!((saved.jurisdiction.as_str(), saved.automatic_reminders), ("DE", Some(false)));

    let years = fiscal_year::Entity::find().all(&db).await.unwrap();
    assert_eq!(years.len(), 1);
    assert_eq!((years[0].start_date.month(), years[0].end_date.month()), (7, 6));
    let periods = fiscal_period::Entity::find().all(&db).await.unwrap();
    assert_eq!(periods.len(), 12);
    let first = periods.iter().find(|p| p.period_number == Some(1)).unwrap();
    assert_eq!(first.start_date, Some(years[0].start_date));
}

#[tokio::test]
async fn logged_time_is_invoiced_with_the_usual_swiss_rate() {
    for (method, home) in [("effective", Some("vat-81")), ("exempt", None)] {
        let mut opts = ConnectOptions::new("sqlite::memory:");
        opts.max_connections(1);
        let db = Database::connect(opts).await.unwrap();
        Migrator::up(&db, None).await.unwrap();
        let jwt = JwtService::new("test", 60, 60);
        SetupService::complete_setup(&db, &jwt, input(method, None)).await.map(|_| ()).unwrap();
        for (id, country) in [("home", "CH"), ("abroad", "US")] {
            db.execute_unprepared(&format!(
                "INSERT INTO contacts (id, contact_type, name1, country, vat_mode, is_active, created_at, \
                 updated_at) VALUES ('{id}', 'company', 'Kunde', '{country}', 'auto', 1, \
                 '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
            ))
            .await
            .unwrap();
        }
        let rate = |contact, chosen| VatResolutionService::sales_rate(&db, contact, chosen);
        assert_eq!(rate("home", None).await.unwrap().as_deref(), home);
        assert_eq!(rate("abroad", None).await.unwrap().as_deref(), Some("vat-ex0"));
        assert_eq!(rate("home", Some("vat-26")).await.unwrap().as_deref(), Some("vat-26"));
        assert!(rate("home", Some("nothing")).await.is_err());
    }
}
