use obsidian_common::{CommonError, Result, UserId};

use super::revoke::Keep;
use super::{AuthService, validate};
use crate::{ClientInfo, hash_token};

impl AuthService {
	/// Changes the password, signs out every other session and forgets other trusted addresses. `keep_token` is the
	/// caller's own session.
	pub async fn change_password(
		&self,
		user_id: UserId,
		current: &str,
		new: &str,
		keep_token: Option<&str>,
		keep_api_tokens: bool,
		client: &ClientInfo,
	) -> Result<()> {
		if !self.verify_user_password(user_id, current).await? {
			return Err(CommonError::Invalid("current password is incorrect".into()));
		}
		let hash = self.hash_new_password(new).await?;
		let keep_hash = keep_token.map(hash_token).unwrap_or_default();
		let mut tx = self.pool().begin().await?;
		let keep = Keep { session_hash: Some(&keep_hash), ip: Some(&client.ip), api_tokens: keep_api_tokens };
		self.replace_password(&mut tx, user_id, &hash, keep).await?;
		tx.commit().await?;
		self.record_event(Some(user_id), "password_changed", Some(&client.ip), None)
			.await
	}

	pub async fn update_email(&self, user_id: UserId, password: &str, email: Option<&str>) -> Result<()> {
		if !self.verify_user_password(user_id, password).await? {
			return Err(CommonError::Invalid("password is incorrect".into()));
		}
		if let Some(email) = email {
			validate::email(email)?;
		}
		sqlx::query("UPDATE users SET email = ? WHERE id = ?")
			.bind(email)
			.bind(user_id)
			.execute(self.pool())
			.await?;
		Ok(())
	}
}
