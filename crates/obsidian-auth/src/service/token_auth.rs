use std::net::IpAddr;

use ipnet::IpNet;
use obsidian_common::{CommonError, InstanceId, Result, UserId};
use sqlx::FromRow;

use super::{AuthService, TOUCH_INTERVAL_SECS};
use crate::policy::pending_sql;
use crate::scope::address_allowed;
use crate::{AuthUser, Permission, TokenScope, hash_token};

#[derive(FromRow)]
struct TokenOwner {
	user_id: UserId,
	username: String,
	is_admin: bool,
	two_factor_pending: bool,
	token_id: i64,
	permissions: Option<i64>,
	instance_ids: Option<String>,
	allowed_ips: Option<String>,
	stale: bool,
	last_used_ip: Option<String>,
}

pub(super) enum TokenLookup {
	Unknown,
	/// The token is valid but limited to addresses that exclude this one.
	Refused,
	Valid(AuthUser),
}

impl AuthService {
	/// `Forbidden` when the token exists but may not be used from `ip`.
	pub async fn user_for_api_token(&self, token: &str, ip: Option<IpAddr>) -> Result<Option<AuthUser>> {
		match self.lookup_api_token(&hash_token(token), ip, true).await? {
			TokenLookup::Unknown => Ok(None),
			TokenLookup::Refused => Err(CommonError::Forbidden(refusal(ip))),
			TokenLookup::Valid(user) => Ok(Some(user)),
		}
	}

	pub(super) async fn lookup_api_token(&self, hash: &str, ip: Option<IpAddr>, touch: bool) -> Result<TokenLookup> {
		let row: Option<TokenOwner> = sqlx::query_as(concat!(
			"SELECT u.id AS user_id, u.username, u.is_admin, ",
			pending_sql!(),
			", t.id AS token_id, t.permissions, t.instance_ids, t.allowed_ips, \
			 coalesce(t.last_used_at, 0) < unixepoch() - ? AS stale, t.last_used_ip FROM api_tokens t \
			 JOIN users u ON u.id = t.user_id \
			 WHERE t.token_hash = ? AND (t.expires_at IS NULL OR t.expires_at > unixepoch())"
		))
		.bind(TOUCH_INTERVAL_SECS)
		.bind(hash)
		.fetch_optional(self.pool())
		.await?;
		let Some(row) = row else {
			return Ok(TokenLookup::Unknown);
		};
		let networks: Vec<IpNet> = row.allowed_ips.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default();
		if !address_allowed(&networks, ip) {
			return Ok(TokenLookup::Refused);
		}
		let address = ip.map(|ip| ip.to_canonical().to_string());
		if touch && (row.stale || (address.is_some() && row.last_used_ip != address)) {
			sqlx::query("UPDATE api_tokens SET last_used_at = unixepoch(), last_used_ip = coalesce(?, last_used_ip) WHERE id = ?")
				.bind(&address)
				.bind(row.token_id)
				.execute(self.pool())
				.await?;
		}
		let instances: Option<Vec<InstanceId>> = row.instance_ids.as_deref().map(serde_json::from_str).transpose()?;
		let scope = (row.permissions.is_some() || instances.is_some()).then(|| TokenScope {
			token_id: row.token_id,
			permissions: row.permissions.map_or(Permission::all(), |bits| Permission::from_bits_truncate(bits as u32)),
			instances,
			owner_is_admin: row.is_admin,
		});
		Ok(TokenLookup::Valid(AuthUser {
			id: row.user_id,
			username: row.username,
			is_admin: row.is_admin && scope.is_none(),
			two_factor_pending: row.two_factor_pending,
			scope,
		}))
	}
}

pub(super) fn refusal(ip: Option<IpAddr>) -> String {
	match ip {
		Some(ip) => format!("this API token can't be used from {}", ip.to_canonical()),
		None => "this API token is limited to certain addresses".into(),
	}
}
