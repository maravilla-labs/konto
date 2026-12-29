//! Authorization for desktop commands, which do not pass through the router.

use konto_common::enums::TokenType;
use konto_common::error::AppError;
use konto_db::entities::role;
use konto_db::repository::user_repo::UserRepo;
use sea_orm::{DatabaseConnection, EntityTrait};

use crate::auth::jwt::JwtService;
use crate::services::setup_service::SetupService;

/// Accept only a valid access token of an active user who is an administrator
/// now, whatever role the token was issued with.
pub async fn require_admin_token(
    db: &DatabaseConnection,
    jwt: &JwtService,
    token: Option<&str>,
) -> Result<(), AppError> {
    let token = token.ok_or_else(|| AppError::Unauthorized("Not signed in".to_string()))?;
    let claims = jwt.verify_token(token)?;
    if claims.token_type != TokenType::Access {
        return Err(AppError::Unauthorized("Invalid token type".to_string()));
    }
    let database = |e: sea_orm::DbErr| AppError::Database(e.to_string());
    let user = UserRepo::find_by_id(db, &claims.sub)
        .await
        .map_err(database)?
        .filter(|u| u.is_active)
        .ok_or_else(|| AppError::Unauthorized("Account is not active".to_string()))?;
    let role = role::Entity::find_by_id(&user.role_id).one(db).await.map_err(database)?;
    if role.is_some_and(|r| r.name == "admin") {
        Ok(())
    } else {
        Err(AppError::Forbidden("Insufficient permissions".to_string()))
    }
}

/// Like [`require_admin_token`], but open while the first user is still to be
/// created: there is nobody to sign in and nothing to protect yet.
pub async fn require_admin_token_or_setup(
    db: &DatabaseConnection,
    jwt: &JwtService,
    token: Option<&str>,
) -> Result<(), AppError> {
    if SetupService::is_setup_needed(db).await? {
        return Ok(());
    }
    require_admin_token(db, jwt, token).await
}
