//! Personal API keys. A key acts as its owner: the role in the database decides
//! on every request, and a deactivated owner's keys stop at once. Routes no key
//! may use are listed in `konto-server/src/access.rs`.

use chrono::{NaiveDate, Utc};
use konto_common::enums::{TokenType, UserRole};
use konto_common::error::AppError;
use konto_db::entities::{api_key, user};
use konto_db::repository::api_key_repo::ApiKeyRepo;
use rand::Rng;
use sea_orm::{DatabaseConnection, DbErr, Set};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::auth::jwt::Claims;
use crate::services::auth_service::AuthService;

const PREFIX: &str = "konto_";
/// Prefix included; the rest stays unknown.
const SHOWN: usize = PREFIX.len() + 6;
const MAX_NAME: usize = 100;

/// Set on requests made with a key instead of a sign-in.
#[derive(Debug, Clone, Copy)]
pub struct KeyAccess {
    pub read_only: bool,
}

pub struct NewKey {
    pub name: String,
    pub read_only: bool,
    pub expires_on: Option<NaiveDate>,
}

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// The same answer whatever is wrong with the key.
fn refused() -> AppError {
    AppError::Unauthorized("Invalid API key".to_string())
}

fn generate() -> String {
    format!("{PREFIX}{}", hex::encode(rand::rng().random::<[u8; 32]>()))
}

pub struct ApiKeyService;

impl ApiKeyService {
    /// Whether this bearer token is meant to be a key and not a sign-in.
    pub fn is_key(token: &str) -> bool {
        token.starts_with(PREFIX)
    }

    /// A key has 256 random bits, so it needs no slow password hash.
    pub fn hash(key: &str) -> String {
        hex::encode(Sha256::digest(key.as_bytes()))
    }

    pub fn is_expired(expires_on: Option<NaiveDate>) -> bool {
        expires_on.is_some_and(|day| day < Utc::now().date_naive())
    }

    /// Returns the key itself as well; it cannot be shown again.
    pub async fn create(
        db: &DatabaseConnection,
        user_id: &str,
        new: NewKey,
    ) -> Result<(api_key::Model, String), AppError> {
        let name = new.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(AppError::BadRequest(format!("The name must have 1 to {MAX_NAME} characters")));
        }
        if Self::is_expired(new.expires_on) {
            return Err(AppError::BadRequest("The last day lies in the past".to_string()));
        }
        let key = generate();
        let model = api_key::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            user_id: Set(user_id.to_string()),
            name: Set(name.to_string()),
            start: Set(key[..SHOWN].to_string()),
            key_hash: Set(Self::hash(&key)),
            read_only: Set(new.read_only),
            expires_on: Set(new.expires_on),
            last_used_on: Set(None),
            created_at: Set(Utc::now().naive_utc()),
        };
        Ok((ApiKeyRepo::create(db, model).await.map_err(database)?, key))
    }

    /// Gives a key that still works a new secret; the old one ends at once. For
    /// programs that renew their access. `None` if it does not work any more.
    pub async fn replace(db: &DatabaseConnection, key: &str) -> Result<Option<String>, AppError> {
        match Self::authenticate(db, key).await {
            Ok(_) => {}
            Err(AppError::Unauthorized(_)) => return Ok(None),
            Err(e) => return Err(e),
        }
        let new = generate();
        let done = ApiKeyRepo::replace_hash(db, &Self::hash(key), &Self::hash(&new), &new[..SHOWN]).await;
        Ok(done.map_err(database)?.then_some(new))
    }

    /// Admins see the keys of everybody, others their own.
    pub async fn list(
        db: &DatabaseConnection,
        claims: &Claims,
    ) -> Result<Vec<(api_key::Model, Option<user::Model>)>, AppError> {
        let only = (claims.role != UserRole::Admin).then_some(claims.sub.as_str());
        ApiKeyRepo::find_with_owner(db, only).await.map_err(database)
    }

    /// Works at once. Somebody else's key looks like a missing one, except to admins.
    pub async fn revoke(db: &DatabaseConnection, claims: &Claims, id: &str) -> Result<api_key::Model, AppError> {
        let key = ApiKeyRepo::find_by_id(db, id).await.map_err(database)?;
        let key = key
            .filter(|k| k.user_id == claims.sub || claims.role == UserRole::Admin)
            .ok_or_else(|| AppError::NotFound("API key not found".to_string()))?;
        ApiKeyRepo::delete(db, id).await.map_err(database)?;
        Ok(key)
    }

    /// Who a key acts as at this moment, and what it is limited to.
    pub async fn authenticate(db: &DatabaseConnection, token: &str) -> Result<(Claims, KeyAccess), AppError> {
        let key = ApiKeyRepo::find_by_hash(db, &Self::hash(token)).await.map_err(database)?;
        let key = key.filter(|k| !Self::is_expired(k.expires_on)).ok_or_else(refused)?;
        let now = usize::try_from(Utc::now().timestamp()).unwrap_or_default();
        let claims = Claims {
            sub: key.user_id,
            email: String::new(),
            role: UserRole::User,
            token_type: TokenType::Access,
            exp: now,
            iat: now,
        };
        let claims = AuthService::current_claims(db, claims).await.map_err(|e| match e {
            AppError::Unauthorized(_) => refused(),
            other => other,
        })?;
        let today = Utc::now().date_naive();
        if key.last_used_on != Some(today) && !crate::services::read_only::is_on() {
            // Not worth refusing a request over.
            if let Err(e) = ApiKeyRepo::set_last_used(db, &key.id, today).await {
                tracing::warn!("Day of last use of an API key: {e}");
            }
        }
        Ok((claims, KeyAccess { read_only: key.read_only }))
    }
}
