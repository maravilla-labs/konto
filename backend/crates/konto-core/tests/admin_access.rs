//! Who may use the desktop backup commands.
#![allow(clippy::unwrap_used)]

use konto_common::enums::UserRole;
use konto_core::auth::admin::{require_admin_token, require_admin_token_or_setup};
use konto_core::auth::jwt::JwtService;
use konto_migration::Migrator;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

async fn setup() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM users").await.unwrap();
    db
}

async fn add_user(db: &DatabaseConnection, id: &str, role: &str, active: bool) {
    let role: String = db
        .query_one(Statement::from_string(
            db.get_database_backend(),
            format!("SELECT id FROM roles WHERE name = '{role}'"),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    db.execute_unprepared(&format!(
        "INSERT INTO users (id, email, password_hash, full_name, role_id, is_active, language, \
         created_at, updated_at) VALUES ('{id}', '{id}@example.com', 'x', '{id}', '{role}', \
         {active}, 'en', '2027-01-01 00:00:00', '2027-01-01 00:00:00')"
    ))
    .await
    .unwrap();
}

#[tokio::test]
async fn only_active_administrators_pass() {
    let db = setup().await;
    let jwt = JwtService::new("secret", 900, 900);
    let token = |id: &str, role| jwt.create_access_token(id, "x@example.com", role).unwrap();

    // Before setup there is no user: restore is open, backup is not.
    require_admin_token_or_setup(&db, &jwt, None).await.unwrap();
    assert!(require_admin_token(&db, &jwt, None).await.is_err());

    add_user(&db, "boss", "admin", true).await;
    add_user(&db, "gone", "admin", false).await;
    add_user(&db, "clerk", "accountant", true).await;

    let good = token("boss", UserRole::Admin);
    require_admin_token(&db, &jwt, Some(&good)).await.unwrap();
    require_admin_token_or_setup(&db, &jwt, Some(&good)).await.unwrap();

    let forged = JwtService::new("other secret", 900, 900);
    let refused = [
        ("no token", None),
        ("nonsense", Some("abc".to_string())),
        ("other secret", forged.create_access_token("boss", "x", UserRole::Admin).ok()),
        ("refresh token", jwt.create_refresh_token("boss", "x", UserRole::Admin).ok()),
        ("deactivated", Some(token("gone", UserRole::Admin))),
        ("deleted user", Some(token("nobody", UserRole::Admin))),
        ("other role", Some(token("clerk", UserRole::Accountant))),
        ("demoted since sign-in", Some(token("clerk", UserRole::Admin))),
    ];
    for (case, token) in &refused {
        let token = token.as_deref();
        assert!(require_admin_token(&db, &jwt, token).await.is_err(), "{case}");
        assert!(require_admin_token_or_setup(&db, &jwt, token).await.is_err(), "{case}");
    }
}
