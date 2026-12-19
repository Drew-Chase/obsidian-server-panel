use std::net::IpAddr;

use obsidian_common::{CommonError, Result, UserId};

use super::AuthService;
use super::token_auth::{TokenLookup, refusal};
use crate::policy::pending_sql;
use crate::{AuthUser, ClientInfo, LoginRequest, hash_token};

const ENROLMENT_PENDING: &str = "two-factor authentication is required but not set up";
const ENROLMENT_REQUIRED: &str = "an administrator requires two-factor authentication; set it up in the panel first";

/// What an SFTP connection signed in with. It is checked again while the connection is open.
#[derive(Debug, Clone)]
pub enum SftpCredential {
	Password { hash: String },
	ApiToken { hash: String, ip: Option<IpAddr> },
	PublicKey { fingerprint: String },
}

#[derive(Debug, Clone)]
pub struct SftpLogin {
	pub user: AuthUser,
	pub credential: SftpCredential,
}

impl AuthService {
	/// `None` means the secret is not an API token at all and should be tried as a password.
	pub async fn sftp_token_login(&self, username: &str, token: &str, client: &ClientInfo) -> Result<Option<SftpLogin>> {
		let hash = hash_token(token);
		let ip = client.ip.parse::<IpAddr>().ok();
		let user = match self.lookup_api_token(&hash, ip, true).await? {
			TokenLookup::Unknown => return Ok(None),
			TokenLookup::Refused => {
				let details = refusal(ip);
				let owner: Option<UserId> = sqlx::query_scalar("SELECT user_id FROM api_tokens WHERE token_hash = ?")
					.bind(&hash)
					.fetch_optional(self.pool())
					.await?;
				self.record_event(owner, "sftp_login_blocked", Some(&client.ip), Some(&details)).await?;
				return Err(CommonError::Unauthorized(details));
			}
			TokenLookup::Valid(user) => user,
		};
		if !user.username.eq_ignore_ascii_case(username) {
			self.record_event(Some(user.id), "sftp_login_failed", Some(&client.ip), None).await?;
			return Err(CommonError::Unauthorized("the API token belongs to another user".into()));
		}
		if user.two_factor_pending {
			self.record_event(Some(user.id), "sftp_login_blocked", Some(&client.ip), Some(ENROLMENT_PENDING)).await?;
			return Err(CommonError::Unauthorized(ENROLMENT_REQUIRED.into()));
		}
		self.record_event(Some(user.id), "sftp_login", Some(&client.ip), Some("API token")).await?;
		Ok(Some(SftpLogin { user, credential: SftpCredential::ApiToken { hash, ip } }))
	}

	pub async fn ssh_key_registered(&self, username: &str, fingerprint: &str) -> Result<bool> {
		Ok(sqlx::query_scalar(
			"SELECT EXISTS (SELECT 1 FROM ssh_keys k JOIN users u ON u.id = k.user_id WHERE k.fingerprint = ? AND u.username = ?)",
		)
		.bind(fingerprint)
		.bind(username)
		.fetch_one(self.pool())
		.await?)
	}

	/// The caller has already checked the signature, so a match on the registered fingerprint is a sign-in. Like API tokens, keys skip the
	/// new-address check and the second factor, because holding the private key is itself the second factor.
	pub async fn sftp_key_login(&self, username: &str, fingerprint: &str, client: &ClientInfo) -> Result<SftpLogin> {
		let row: Option<(UserId, String, bool, bool, i64, String)> = sqlx::query_as(concat!(
			"SELECT u.id, u.username, u.is_admin, ",
			pending_sql!(),
			", k.id, k.name FROM ssh_keys k JOIN users u ON u.id = k.user_id \
			 WHERE k.fingerprint = ? AND u.username = ?"
		))
		.bind(fingerprint)
		.bind(username)
		.fetch_optional(self.pool())
		.await?;
		let Some((id, username, is_admin, two_factor_pending, key_id, name)) = row else {
			return Err(CommonError::Unauthorized("the key is not registered for this user".into()));
		};
		if two_factor_pending {
			self.record_event(Some(id), "sftp_login_blocked", Some(&client.ip), Some(ENROLMENT_PENDING)).await?;
			return Err(CommonError::Unauthorized(ENROLMENT_REQUIRED.into()));
		}
		sqlx::query("UPDATE ssh_keys SET last_used_at = unixepoch() WHERE id = ?").bind(key_id).execute(self.pool()).await?;
		let user = AuthUser { id, username, is_admin, two_factor_pending, scope: None };
		let details = format!("SSH key {name}");
		self.record_event(Some(user.id), "sftp_login", Some(&client.ip), Some(&details)).await?;
		Ok(SftpLogin { user, credential: SftpCredential::PublicKey { fingerprint: fingerprint.to_owned() } })
	}

	/// SFTP has no step for a second factor, so a password is refused wherever the panel's own login would ask for one.
	pub async fn sftp_password_login(
		&self,
		username: &str,
		password: &str,
		client: &ClientInfo,
		smtp_enabled: bool,
	) -> Result<SftpLogin> {
		let request = LoginRequest {
			username: username.to_owned(),
			password: password.to_owned(),
			totp_code: None,
			email_code: None,
		};
		let row = self.authenticate_password(&request, client, "sftp_login_failed").await?;
		if row.two_factor_pending {
			self.record_event(Some(row.id), "sftp_login_blocked", Some(&client.ip), Some(ENROLMENT_PENDING)).await?;
			return Err(CommonError::Unauthorized(ENROLMENT_REQUIRED.into()));
		}
		if row.totp_enabled {
			self.record_event(Some(row.id), "sftp_login_blocked", Some(&client.ip), Some("two-factor authentication is on"))
				.await?;
			return Err(CommonError::Unauthorized("this account needs an API token for SFTP".into()));
		}
		if !self.refresh_trusted_ip(row.id, client).await? {
			if smtp_enabled && row.email.is_some() {
				self.record_event(Some(row.id), "sftp_login_blocked", Some(&client.ip), Some("new address")).await?;
				let body = format!(
					"An SFTP sign-in from {} used your password but was refused, because the address is new. If this was you, sign in to \
					 the panel from there first or use an API token. If not, change your password.",
					client.ip
				);
				self.notify(row.id, "security", "SFTP sign-in refused", &body).await?;
				return Err(CommonError::Unauthorized("this address has not been verified yet".into()));
			}
			self.trust_new_ip(row.id, client, "notified").await?;
		}
		self.record_event(Some(row.id), "sftp_login", Some(&client.ip), None).await?;
		let user = self.user(row.id).await?.ok_or_else(|| CommonError::Unauthorized("the account no longer exists".into()))?;
		Ok(SftpLogin { user, credential: SftpCredential::Password { hash: row.password_hash } })
	}

	/// The signed-in user, or `None` once the password, token, key or account it used is no longer valid.
	pub async fn revalidate_sftp(&self, login: &SftpLogin) -> Result<Option<AuthUser>> {
		let (sql, secret) = match &login.credential {
			SftpCredential::Password { hash } => (
				concat!(
					"SELECT id, username, is_admin, ",
					pending_sql!(),
					" FROM users WHERE id = ? AND password_hash = ? AND totp_enabled = 0"
				),
				hash,
			),
			SftpCredential::ApiToken { hash, ip } => {
				let user = match self.lookup_api_token(hash, *ip, false).await? {
					TokenLookup::Valid(user) if user.id == login.user.id => Some(user),
					_ => None,
				};
				return Ok(user.filter(|user| !user.two_factor_pending));
			}
			SftpCredential::PublicKey { fingerprint } => (
				concat!(
					"SELECT u.id, u.username, u.is_admin, ",
					pending_sql!(),
					" FROM users u JOIN ssh_keys k ON k.user_id = u.id WHERE u.id = ? AND k.fingerprint = ?"
				),
				fingerprint,
			),
		};
		let user: Option<AuthUser> = sqlx::query_as(sql).bind(login.user.id).bind(secret).fetch_optional(self.pool()).await?;
		Ok(user.filter(|user| !user.two_factor_pending))
	}
}
