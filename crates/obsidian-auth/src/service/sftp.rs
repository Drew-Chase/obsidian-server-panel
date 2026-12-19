use obsidian_common::{CommonError, Result};

use super::AuthService;
use crate::{AuthUser, ClientInfo, LoginRequest, hash_token};

/// What an SFTP connection signed in with. It is checked again while the connection is open.
#[derive(Debug, Clone)]
pub enum SftpCredential {
	Password { hash: String },
	ApiToken { hash: String },
}

#[derive(Debug, Clone)]
pub struct SftpLogin {
	pub user: AuthUser,
	pub credential: SftpCredential,
}

impl AuthService {
	/// `None` means the secret is not an API token at all and should be tried as a password.
	pub async fn sftp_token_login(&self, username: &str, token: &str, client: &ClientInfo) -> Result<Option<SftpLogin>> {
		let Some(user) = self.user_for_api_token(token).await? else {
			return Ok(None);
		};
		if !user.username.eq_ignore_ascii_case(username) {
			self.record_event(Some(user.id), "sftp_login_failed", Some(&client.ip), None).await?;
			return Err(CommonError::Unauthorized("the API token belongs to another user".into()));
		}
		self.record_event(Some(user.id), "sftp_login", Some(&client.ip), Some("API token")).await?;
		Ok(Some(SftpLogin { user, credential: SftpCredential::ApiToken { hash: hash_token(token) } }))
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
			self.trust_new_ip(&row, client, "notified").await?;
		}
		self.record_event(Some(row.id), "sftp_login", Some(&client.ip), None).await?;
		let user = self.user(row.id).await?.ok_or_else(|| CommonError::Unauthorized("the account no longer exists".into()))?;
		Ok(SftpLogin { user, credential: SftpCredential::Password { hash: row.password_hash } })
	}

	/// The signed-in user, or `None` once the password, token or account it used is no longer valid.
	pub async fn revalidate_sftp(&self, login: &SftpLogin) -> Result<Option<AuthUser>> {
		let (sql, hash) = match &login.credential {
			SftpCredential::Password { hash } => {
				("SELECT id, username, is_admin FROM users WHERE id = ? AND password_hash = ? AND totp_enabled = 0", hash)
			}
			SftpCredential::ApiToken { hash } => (
				"SELECT u.id, u.username, u.is_admin FROM users u JOIN api_tokens t ON t.user_id = u.id \
				 WHERE u.id = ? AND t.token_hash = ? AND (t.expires_at IS NULL OR t.expires_at > unixepoch())",
				hash,
			),
		};
		Ok(sqlx::query_as(sql).bind(login.user.id).bind(hash).fetch_optional(self.pool()).await?)
	}
}
