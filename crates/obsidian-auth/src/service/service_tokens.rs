use std::sync::PoisonError;

use obsidian_common::{CommonError, Result, UserId};
use serde::Serialize;
use sqlx::FromRow;
use utoipa::ToSchema;

use super::AuthService;
use crate::model::{serialize_optional_timestamp, serialize_timestamp};
use crate::{generate_token, hash_token};

/// Marks a bearer token as a service token, so it is never looked up as a user's API token.
pub const SERVICE_TOKEN_PREFIX: &str = "obs_svc_";
pub const ENVIRONMENT_TOKEN_NAME: &str = "OBSIDIAN_SERVICE_TOKEN";
const MIN_ENVIRONMENT_TOKEN_CHARS: usize = 32;
const NAME_MAX_CHARS: usize = 64;
const TOUCH_INTERVAL_SECS: i64 = 60;

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct ServiceTokenInfo {
	pub id: i64,
	pub name: String,
	pub created_by: Option<i64>,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub last_used_at: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NewServiceToken {
	#[serde(flatten)]
	pub info: ServiceTokenInfo,
	/// Shown once; only its hash is stored.
	pub token: String,
}

/// A billing or provisioning system that signed in with a service token.
#[derive(Debug, Clone)]
pub struct ServiceClient {
	/// `None` for the token set by `OBSIDIAN_SERVICE_TOKEN`.
	pub token_id: Option<i64>,
	pub name: String,
}

impl ServiceClient {
	pub fn label(&self) -> String {
		format!("service token {}", self.name)
	}
}

impl AuthService {
	/// Accepts the token from `OBSIDIAN_SERVICE_TOKEN` as a service token that can't be revoked in the panel.
	pub fn pin_service_token(&self, token: &str) -> Result<()> {
		let token = token.trim();
		if token.chars().count() < MIN_ENVIRONMENT_TOKEN_CHARS {
			return Err(CommonError::Invalid(format!(
				"{ENVIRONMENT_TOKEN_NAME} must be at least {MIN_ENVIRONMENT_TOKEN_CHARS} characters"
			)));
		}
		*self.environment_token.write().unwrap_or_else(PoisonError::into_inner) = Some(blake3::hash(token.as_bytes()));
		Ok(())
	}

	pub fn has_pinned_service_token(&self) -> bool {
		self.environment_token.read().unwrap_or_else(PoisonError::into_inner).is_some()
	}

	pub async fn create_service_token(&self, actor: UserId, name: &str) -> Result<NewServiceToken> {
		let name = name.trim();
		if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
			return Err(CommonError::Invalid(format!("token name must be 1-{NAME_MAX_CHARS} characters")));
		}
		let token = format!("{SERVICE_TOKEN_PREFIX}{}", generate_token());
		let info: ServiceTokenInfo = sqlx::query_as(
			"INSERT INTO service_tokens (name, token_hash, created_by) VALUES (?, ?, ?) \
			 RETURNING id, name, created_by, created_at, last_used_at",
		)
		.bind(name)
		.bind(hash_token(&token))
		.bind(actor)
		.fetch_one(self.pool())
		.await?;
		self.record_event(Some(actor), "service_token_created", None, Some(name)).await?;
		Ok(NewServiceToken { info, token })
	}

	pub async fn list_service_tokens(&self) -> Result<Vec<ServiceTokenInfo>> {
		Ok(sqlx::query_as("SELECT id, name, created_by, created_at, last_used_at FROM service_tokens ORDER BY id")
			.fetch_all(self.pool())
			.await?)
	}

	pub async fn revoke_service_token(&self, actor: UserId, id: i64) -> Result<()> {
		let name: Option<String> = sqlx::query_scalar("DELETE FROM service_tokens WHERE id = ? RETURNING name")
			.bind(id)
			.fetch_optional(self.pool())
			.await?;
		let Some(name) = name else {
			return Err(CommonError::NotFound(format!("service token {id}")));
		};
		self.record_event(Some(actor), "service_token_revoked", None, Some(&name)).await
	}

	pub async fn service_for_token(&self, token: &str) -> Result<Option<ServiceClient>> {
		let pinned = *self.environment_token.read().unwrap_or_else(PoisonError::into_inner);
		if pinned.is_some_and(|pinned| pinned == blake3::hash(token.as_bytes())) {
			return Ok(Some(ServiceClient { token_id: None, name: ENVIRONMENT_TOKEN_NAME.into() }));
		}
		if !token.starts_with(SERVICE_TOKEN_PREFIX) {
			return Ok(None);
		}
		let row: Option<(i64, String, bool)> = sqlx::query_as(
			"SELECT id, name, coalesce(last_used_at, 0) < unixepoch() - ? FROM service_tokens WHERE token_hash = ?",
		)
		.bind(TOUCH_INTERVAL_SECS)
		.bind(hash_token(token))
		.fetch_optional(self.pool())
		.await?;
		let Some((id, name, stale)) = row else {
			return Ok(None);
		};
		if stale {
			sqlx::query("UPDATE service_tokens SET last_used_at = unixepoch() WHERE id = ?")
				.bind(id)
				.execute(self.pool())
				.await?;
		}
		Ok(Some(ServiceClient { token_id: Some(id), name }))
	}
}
