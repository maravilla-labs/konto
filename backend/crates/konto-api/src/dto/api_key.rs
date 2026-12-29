use chrono::NaiveDate;
use konto_db::entities::{api_key, user};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ApiKeyResponse {
    pub id: String,
    pub name: String,
    /// The first characters, to recognise the key
    pub start: String,
    pub read_only: bool,
    /// The last day it works; none if it does not expire
    pub expires_on: Option<NaiveDate>,
    pub expired: bool,
    pub last_used_on: Option<NaiveDate>,
    pub created_at: String,
    pub user_id: String,
    pub user_name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateApiKeyRequest {
    /// What it is for, 1 to 100 characters
    pub name: String,
    /// Limits the key to reading. This is the default.
    #[serde(default = "yes")]
    #[schema(default = true)]
    pub read_only: bool,
    /// The last day it works; left out, it does not expire
    pub expires_on: Option<NaiveDate>,
}

fn yes() -> bool {
    true
}

/// Not `Debug`, so the key cannot end up in a log.
#[derive(Serialize, ToSchema)]
pub struct CreatedApiKeyResponse {
    #[serde(flatten)]
    pub details: ApiKeyResponse,
    /// The key itself. It is not stored and cannot be shown again.
    pub key: String,
}

impl ApiKeyResponse {
    pub fn from_model(key: api_key::Model, owner: Option<user::Model>, expired: bool) -> Self {
        Self {
            id: key.id,
            name: key.name,
            start: key.start,
            read_only: key.read_only,
            expires_on: key.expires_on,
            expired,
            last_used_on: key.last_used_on,
            created_at: key.created_at.to_string(),
            user_id: key.user_id,
            user_name: owner.map(|u| u.full_name).unwrap_or_default(),
        }
    }
}
