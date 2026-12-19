mod accounts;
mod conflicts;
mod email;
mod events;
mod invites;
mod login;
mod notifications;
mod passkeys;
mod provisioning;
mod recovery;
mod revoke;
mod service_tokens;
mod settings;
mod sessions;
mod sftp;
mod sso;
mod sso_accounts;
mod ssh_keys;
mod suspension;
mod token_auth;
mod tokens;
mod totp;
mod trusted;
mod two_factor;
mod users;
mod validate;

use std::sync::{Arc, RwLock};

use obsidian_common::{CommonError, EventBus, InstanceId, Result, UserId};
use obsidian_db::Db;
use sqlx::{SqliteConnection, SqlitePool};

use crate::passkey::Ceremonies;
use crate::policy::pending_sql;
use crate::{
	AuthUser, ClientInfo, NewUser, Permission, SecretBox, UserProfile, hash_password, hash_token, verify_password,
};

use revoke::Keep;

pub use email::{EmailChange, EmailVerification};
pub use login::LoginOutcome;
pub use provisioning::{AccountSpec, Provisioned};
pub use recovery::PasswordResetRequest;
pub use service_tokens::{ENVIRONMENT_TOKEN_NAME, NewServiceToken, SERVICE_TOKEN_PREFIX, ServiceClient, ServiceTokenInfo};
pub use sftp::{SftpCredential, SftpLogin};
pub use sso::{SsoError, SsoFailure, SsoIntent, SsoOutcome, SsoStart};
pub use suspension::suspension_reason;

pub const SESSION_TTL_SECS: i64 = 30 * 24 * 60 * 60;
const DEFAULT_INSTANCE_LIMIT: i64 = 5;
pub(crate) const TOUCH_INTERVAL_SECS: i64 = 60;

macro_rules! profile_select {
	($tail:literal) => {
		concat!(
			"SELECT id, username, email, email_verified_at IS NOT NULL AS email_verified, ",
			"(SELECT v.email FROM email_verifications v WHERE v.user_id = users.id AND v.used_at IS NULL ",
			"ORDER BY v.id DESC LIMIT 1) AS pending_email, ",
			"is_admin, instance_limit, totp_enabled, totp_every_login, created_at, external_id, suspended_at, suspension_reason, ",
			"password_hash <> '' AS has_password, ",
			crate::policy::policy_sql!(),
			" AS two_factor_policy FROM users ",
			$tail
		)
	};
}
use profile_select;

#[derive(Debug, Clone)]
pub struct AuthService {
	db: Db,
	bus: EventBus,
	secrets: SecretBox,
	environment_token: Arc<RwLock<Option<blake3::Hash>>>,
	ceremonies: Ceremonies,
	sso: sso::SsoState,
}

impl AuthService {
	pub fn new(db: Db, bus: EventBus, secrets: SecretBox) -> Self {
		Self { db, bus, secrets, environment_token: Arc::default(), ceremonies: Ceremonies::default(), sso: sso::SsoState::default() }
	}

	fn pool(&self) -> &SqlitePool {
		self.db.pool()
	}

	pub fn secrets(&self) -> &SecretBox {
		&self.secrets
	}

	pub async fn user(&self, user_id: UserId) -> Result<Option<AuthUser>> {
		let user = sqlx::query_as(concat!("SELECT id, username, is_admin, ", pending_sql!(), " FROM users WHERE id = ?"))
			.bind(user_id)
			.fetch_optional(self.pool())
			.await?;
		Ok(user)
	}

	pub async fn setup_required(&self) -> Result<bool> {
		let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
			.fetch_one(self.pool())
			.await?;
		Ok(users == 0)
	}

	pub async fn create_first_admin(&self, user: &NewUser) -> Result<UserProfile> {
		validate::username(&user.username)?;
		validate::password(&user.password)?;
		let hash = offload_hash(user.password.clone()).await?;
		let mut tx = self.pool().begin().await?;
		let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)")
			.fetch_one(&mut *tx)
			.await?;
		if exists {
			return Err(CommonError::Conflict("setup has already been completed".into()));
		}
		let id = insert_user(&mut tx, user, &hash, true, DEFAULT_INSTANCE_LIMIT).await?;
		tx.commit().await?;
		self.profile(id).await
	}

	/// Creates the first administrator from headless `OBSIDIAN_ADMIN_*` settings. Returns false when users already exist.
	pub async fn bootstrap_admin(&self, username: &str, email: Option<&str>, password: &str) -> Result<bool> {
		if !self.setup_required().await? {
			return Ok(false);
		}
		let user = NewUser {
			username: username.to_owned(),
			email: email.map(str::to_owned),
			password: password.to_owned(),
			is_admin: true,
			instance_limit: None,
		};
		self.create_first_admin(&user).await?;
		Ok(true)
	}

	pub async fn profile(&self, user_id: UserId) -> Result<UserProfile> {
		sqlx::query_as(profile_select!("WHERE id = ?"))
			.bind(user_id)
			.fetch_optional(self.pool())
			.await?
			.ok_or_else(|| CommonError::NotFound(format!("user {user_id}")))
	}

	pub async fn user_for_session(&self, token: &str) -> Result<Option<AuthUser>> {
		let row: Option<(UserId, String, bool, bool, i64, bool)> = sqlx::query_as(concat!(
			"SELECT u.id, u.username, u.is_admin, ",
			pending_sql!(),
			", s.id, s.last_seen_at < unixepoch() - ? FROM sessions s \
			 JOIN users u ON u.id = s.user_id \
			 WHERE s.token_hash = ? AND s.expires_at > unixepoch()"
		))
		.bind(TOUCH_INTERVAL_SECS)
		.bind(hash_token(token))
		.fetch_optional(self.pool())
		.await?;
		let Some((id, username, is_admin, two_factor_pending, session_id, stale)) = row else {
			return Ok(None);
		};
		if stale {
			sqlx::query("UPDATE sessions SET last_seen_at = unixepoch() WHERE id = ?")
				.bind(session_id)
				.execute(self.pool())
				.await?;
		}
		Ok(Some(AuthUser { id, username, is_admin, two_factor_pending, scope: None }))
	}

	pub async fn logout(&self, token: &str) -> Result<()> {
		sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
			.bind(hash_token(token))
			.execute(self.pool())
			.await?;
		Ok(())
	}

	/// What `user` may do on `instance`, narrowed to the token's limits when the request used a limited API token.
	/// While the server, its owner or `user` is suspended, members keep only [`Permission::SUSPENDED`]; administrators keep
	/// everything, but a suspended server still cannot start.
	pub async fn instance_permission(&self, user: &AuthUser, instance: InstanceId) -> Result<Permission> {
		match &user.scope {
			Some(scope) if !scope.reaches(instance) => Ok(Permission::empty()),
			Some(scope) => Ok(scope.restrict(instance, self.held_permission(user.id, scope.owner_is_admin, instance).await?)),
			None => self.held_permission(user.id, user.is_admin, instance).await,
		}
	}

	async fn held_permission(&self, user_id: UserId, is_admin: bool, instance: InstanceId) -> Result<Permission> {
		if is_admin {
			return Ok(Permission::all());
		}
		let row: Option<(UserId, bool, Option<i64>)> = sqlx::query_as(
			"SELECT i.owner_id, \
			 i.suspended_at IS NOT NULL OR o.suspended_at IS NOT NULL OR EXISTS (SELECT 1 FROM users me WHERE me.id = ? AND me.suspended_at IS NOT NULL), \
			 (SELECT m.permissions FROM instance_members m WHERE m.instance_id = i.id AND m.user_id = ?) \
			 FROM instances i JOIN users o ON o.id = i.owner_id WHERE i.id = ?",
		)
		.bind(user_id)
		.bind(user_id)
		.bind(instance)
		.fetch_optional(self.pool())
		.await?;
		let Some((owner, suspended, bits)) = row else {
			return Err(CommonError::NotFound(format!("instance {instance}")));
		};
		let granted = if owner == user_id { Permission::all() } else { Permission::from_bits_truncate(bits.unwrap_or(0) as u32) };
		Ok(if suspended { granted & Permission::SUSPENDED } else { granted })
	}

	/// Replaces a password from the CLI, signs the user out everywhere and revokes their API tokens.
	pub async fn reset_password(&self, username: &str, password: &str) -> Result<()> {
		let hash = offload_hash(password.to_owned()).await?;
		let mut tx = self.pool().begin().await?;
		let user_id: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE username = ? COLLATE NOCASE")
			.bind(username)
			.fetch_optional(&mut *tx)
			.await?;
		let Some(user_id) = user_id else {
			return Err(CommonError::NotFound(format!("user {username}")));
		};
		self.replace_password(&mut tx, user_id, &hash, Keep::default()).await?;
		tx.commit().await?;
		self.record_event(Some(user_id), "password_reset_by_cli", None, None).await
	}

	pub async fn start_session(&self, user_id: UserId, client: &ClientInfo) -> Result<String> {
		let token = crate::generate_token();
		let mut tx = self.pool().begin().await?;
		sqlx::query("DELETE FROM sessions WHERE user_id = ? AND expires_at <= unixepoch()")
			.bind(user_id)
			.execute(&mut *tx)
			.await?;
		sqlx::query(
			"INSERT INTO sessions (user_id, token_hash, ip, user_agent, expires_at) \
			 VALUES (?, ?, ?, ?, unixepoch() + ?)",
		)
		.bind(user_id)
		.bind(hash_token(&token))
		.bind(&client.ip)
		.bind(&client.user_agent)
		.bind(SESSION_TTL_SECS)
		.execute(&mut *tx)
		.await?;
		tx.commit().await?;
		Ok(token)
	}

	pub(crate) async fn verify_user_password(&self, user_id: UserId, password: &str) -> Result<bool> {
		let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
			.bind(user_id)
			.fetch_optional(self.pool())
			.await?;
		let Some(hash) = hash else {
			return Ok(false);
		};
		let password = password.to_owned();
		offload(move || verify_password(&password, &hash)).await
	}

	pub(crate) async fn hash_new_password(&self, password: &str) -> Result<String> {
		validate::password(password)?;
		offload_hash(password.to_owned()).await
	}
}

pub(crate) async fn offload<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
	tokio::task::spawn_blocking(work)
		.await
		.map_err(|e| CommonError::Other(format!("background task failed: {e}")))
}

async fn offload_hash(password: String) -> Result<String> {
	offload(move || hash_password(&password)).await?
}

pub(crate) async fn insert_user(
	conn: &mut SqliteConnection,
	user: &NewUser,
	password_hash: &str,
	is_admin: bool,
	instance_limit: i64,
) -> Result<UserId> {
	validate::username(&user.username)?;
	let email = validate::normalize_email(user.email.as_deref())?;
	sqlx::query_scalar(
		"INSERT INTO users (username, email, password_hash, is_admin, instance_limit) \
		 VALUES (?, ?, ?, ?, ?) RETURNING id",
	)
	.bind(&user.username)
	.bind(email)
	.bind(password_hash)
	.bind(is_admin)
	.bind(instance_limit)
	.fetch_one(conn)
	.await
	.map_err(conflicts::taken)
}

pub(crate) fn default_instance_limit(requested: Option<i64>) -> i64 {
	requested.unwrap_or(DEFAULT_INSTANCE_LIMIT).max(0)
}
