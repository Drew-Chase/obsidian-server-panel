use obsidian_common::{CommonError, Result, UserId};

use super::AuthService;
use crate::{SessionInfo, hash_token};

impl AuthService {
	/// Signed-in browsers, most recently used first. `current` is the caller's own session token.
	pub async fn list_sessions(&self, user_id: UserId, current: Option<&str>) -> Result<Vec<SessionInfo>> {
		Ok(sqlx::query_as(
			"SELECT id, ip, user_agent, created_at, last_seen_at, expires_at, token_hash = ? AS current \
			 FROM sessions WHERE user_id = ? AND expires_at > unixepoch() ORDER BY current DESC, last_seen_at DESC",
		)
		.bind(current.map(hash_token).unwrap_or_default())
		.bind(user_id)
		.fetch_all(self.pool())
		.await?)
	}

	pub async fn revoke_session(&self, user_id: UserId, id: i64) -> Result<()> {
		let ip: Option<Option<String>> = sqlx::query_scalar("DELETE FROM sessions WHERE id = ? AND user_id = ? RETURNING ip")
			.bind(id)
			.bind(user_id)
			.fetch_optional(self.pool())
			.await?;
		let Some(ip) = ip else {
			return Err(CommonError::NotFound(format!("session {id}")));
		};
		self.record_event(Some(user_id), "session_revoked", ip.as_deref(), None).await
	}

	/// Signs out every session except `keep`, the caller's own. Returns how many ended.
	pub async fn revoke_other_sessions(&self, user_id: UserId, keep: Option<&str>) -> Result<u64> {
		let ended = sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash <> ?")
			.bind(user_id)
			.bind(keep.map(hash_token).unwrap_or_default())
			.execute(self.pool())
			.await?
			.rows_affected();
		if ended > 0 {
			let details = format!("{ended} signed out");
			self.record_event(Some(user_id), "sessions_revoked", None, Some(&details)).await?;
		}
		Ok(ended)
	}
}
