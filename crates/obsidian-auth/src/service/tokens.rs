use std::collections::BTreeSet;

use obsidian_common::{CommonError, InstanceId, Result, UserId};
use sqlx::FromRow;

use super::AuthService;
use crate::scope::parse_networks;
use crate::{ApiTokenInfo, ApiTokenRequest, NewApiToken, Permission, generate_token, hash_token};

const NAME_MAX_CHARS: usize = 64;
const MAX_EXPIRY_DAYS: i64 = 3650;
const MAX_INSTANCES: usize = 256;
const SECS_PER_DAY: i64 = 86_400;

macro_rules! token_columns {
	() => {
		"id, name, created_at, expires_at, last_used_at, last_used_ip, permissions, instance_ids, allowed_ips"
	};
}

#[derive(FromRow)]
struct TokenRow {
	id: i64,
	name: String,
	created_at: i64,
	expires_at: Option<i64>,
	last_used_at: Option<i64>,
	last_used_ip: Option<String>,
	permissions: Option<i64>,
	instance_ids: Option<String>,
	allowed_ips: Option<String>,
}

impl TokenRow {
	fn into_info(self) -> Result<ApiTokenInfo> {
		Ok(ApiTokenInfo {
			id: self.id,
			name: self.name,
			created_at: self.created_at,
			expires_at: self.expires_at,
			last_used_at: self.last_used_at,
			last_used_ip: self.last_used_ip,
			permissions: self.permissions.map(|bits| Permission::from_bits_truncate(bits as u32).names()),
			instance_ids: self.instance_ids.as_deref().map(serde_json::from_str).transpose()?,
			allowed_ips: self.allowed_ips.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default(),
		})
	}
}

struct Limits {
	expires_at: Option<i64>,
	permissions: Option<Permission>,
	instances: Option<Vec<InstanceId>>,
	allowed_ips: Vec<String>,
}

impl AuthService {
	pub async fn create_api_token(&self, user_id: UserId, request: &ApiTokenRequest) -> Result<NewApiToken> {
		let name = request.name.trim();
		if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
			return Err(CommonError::Invalid(format!("token name must be 1-{NAME_MAX_CHARS} characters")));
		}
		let limits = self.token_limits(user_id, request).await?;
		let token = generate_token();
		let row: TokenRow = sqlx::query_as(concat!(
			"INSERT INTO api_tokens (user_id, name, token_hash, expires_at, permissions, instance_ids, allowed_ips) \
			 VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING ",
			token_columns!()
		))
		.bind(user_id)
		.bind(name)
		.bind(hash_token(&token))
		.bind(limits.expires_at)
		.bind(limits.permissions.map(|permissions| i64::from(permissions.bits())))
		.bind(limits.instances.as_ref().map(serde_json::to_string).transpose()?)
		.bind((!limits.allowed_ips.is_empty()).then(|| serde_json::to_string(&limits.allowed_ips)).transpose()?)
		.fetch_one(self.pool())
		.await?;
		let info = row.into_info()?;
		self.record_event(Some(user_id), "api_token_created", None, Some(&describe(&info))).await?;
		Ok(NewApiToken { info, token })
	}

	pub async fn list_api_tokens(&self, user_id: UserId) -> Result<Vec<ApiTokenInfo>> {
		let rows: Vec<TokenRow> =
			sqlx::query_as(concat!("SELECT ", token_columns!(), " FROM api_tokens WHERE user_id = ? ORDER BY id"))
				.bind(user_id)
				.fetch_all(self.pool())
				.await?;
		rows.into_iter().map(TokenRow::into_info).collect()
	}

	pub async fn revoke_api_token(&self, user_id: UserId, id: i64) -> Result<()> {
		let result = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND user_id = ?")
			.bind(id)
			.bind(user_id)
			.execute(self.pool())
			.await?;
		if result.rows_affected() == 0 {
			return Err(CommonError::NotFound(format!("api token {id}")));
		}
		self.record_event(Some(user_id), "api_token_revoked", None, None).await
	}

	async fn token_limits(&self, user_id: UserId, request: &ApiTokenRequest) -> Result<Limits> {
		let now = chrono::Utc::now().timestamp();
		let latest = now + MAX_EXPIRY_DAYS * SECS_PER_DAY;
		let expires_at = match (request.expires_at, request.expires_in_days) {
			(Some(at), _) if at.timestamp() <= now => {
				return Err(CommonError::Invalid("the expiry date must be in the future".into()));
			}
			(Some(at), _) if at.timestamp() > latest => {
				return Err(CommonError::Invalid(format!("a token can last at most {MAX_EXPIRY_DAYS} days")));
			}
			(Some(at), _) => Some(at.timestamp()),
			(None, Some(days)) => Some(now + days.clamp(1, MAX_EXPIRY_DAYS) * SECS_PER_DAY),
			(None, None) => None,
		};
		let permissions = request.permissions.as_deref().map(parse_permissions).transpose()?;
		let instances = match request.instance_ids.as_deref() {
			Some(ids) => Some(self.reachable_instances(user_id, ids).await?),
			None => None,
		};
		let allowed_ips = parse_networks(&request.allowed_ips)?.iter().map(ToString::to_string).collect();
		Ok(Limits { expires_at, permissions, instances, allowed_ips })
	}

	async fn reachable_instances(&self, user_id: UserId, ids: &[InstanceId]) -> Result<Vec<InstanceId>> {
		let ids: BTreeSet<InstanceId> = ids.iter().copied().collect();
		if ids.is_empty() {
			return Err(CommonError::Invalid("choose at least one server or leave the token unlimited".into()));
		}
		if ids.len() > MAX_INSTANCES {
			return Err(CommonError::Invalid(format!("a token can be limited to at most {MAX_INSTANCES} servers")));
		}
		let user = self.user(user_id).await?.ok_or_else(|| CommonError::NotFound(format!("user {user_id}")))?;
		for &id in &ids {
			let reachable = match self.instance_permission(&user, id).await {
				Ok(granted) => !granted.is_empty(),
				Err(CommonError::NotFound(_)) => false,
				Err(error) => return Err(error),
			};
			if !reachable {
				return Err(CommonError::Invalid(format!("server {id} does not exist or you have no access to it")));
			}
		}
		Ok(ids.into_iter().collect())
	}
}

fn parse_permissions(names: &[String]) -> Result<Permission> {
	if names.is_empty() {
		return Err(CommonError::Invalid("choose at least one permission or leave the token unlimited".into()));
	}
	names.iter().try_fold(Permission::empty(), |granted, name| {
		Permission::by_name(name)
			.map(|flag| granted | flag)
			.ok_or_else(|| CommonError::Invalid(format!("unknown permission {name}")))
	})
}

fn describe(info: &ApiTokenInfo) -> String {
	let mut limits = Vec::new();
	if let Some(permissions) = &info.permissions {
		limits.push(format!("{} permissions", permissions.len()));
	}
	if let Some(ids) = &info.instance_ids {
		limits.push(format!("{} servers", ids.len()));
	}
	if !info.allowed_ips.is_empty() {
		limits.push(format!("from {}", info.allowed_ips.join(", ")));
	}
	if limits.is_empty() { info.name.clone() } else { format!("{} ({})", info.name, limits.join("; ")) }
}
