use obsidian_common::{CommonError, Result, UserId};

use super::AuthService;
use super::revoke::Keep;
use crate::{ClientInfo, hash_token};

impl AuthService {
	/// Changes the password, signs out every other session and forgets other trusted addresses. `keep_token` is the
	/// caller's own session. An account created by single sign-on has no password yet, so its first one needs no current
	/// password and ends nothing.
	pub async fn change_password(
		&self,
		user_id: UserId,
		current: &str,
		new: &str,
		keep_token: Option<&str>,
		keep_api_tokens: bool,
		client: &ClientInfo,
	) -> Result<()> {
		if !self.has_password(user_id).await? {
			return self.set_first_password(user_id, new, client).await;
		}
		if !self.verify_user_password(user_id, current).await? {
			return Err(CommonError::Invalid("current password is incorrect".into()));
		}
		let hash = self.hash_new_password(new).await?;
		let keep_hash = keep_token.map(hash_token).unwrap_or_default();
		let mut tx = self.pool().begin().await?;
		let keep = Keep { session_hash: Some(&keep_hash), ip: Some(&client.ip), tokens_and_keys: keep_api_tokens };
		self.replace_password(&mut tx, user_id, &hash, keep).await?;
		tx.commit().await?;
		self.record_event(Some(user_id), "password_changed", Some(&client.ip), None)
			.await
	}

	async fn has_password(&self, user_id: UserId) -> Result<bool> {
		let has: Option<bool> = sqlx::query_scalar("SELECT password_hash <> '' FROM users WHERE id = ?")
			.bind(user_id)
			.fetch_optional(self.pool())
			.await?;
		has.ok_or_else(|| CommonError::NotFound(format!("user {user_id}")))
	}

	async fn set_first_password(&self, user_id: UserId, new: &str, client: &ClientInfo) -> Result<()> {
		let hash = self.hash_new_password(new).await?;
		let updated = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ? AND password_hash = ''")
			.bind(hash)
			.bind(user_id)
			.execute(self.pool())
			.await?;
		if updated.rows_affected() == 0 {
			return Err(CommonError::Conflict("a password was set meanwhile, enter it as the current password".into()));
		}
		self.record_event(Some(user_id), "password_set", Some(&client.ip), None).await
	}
}
