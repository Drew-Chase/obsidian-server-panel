use obsidian_common::{Result, UserId};
use sqlx::SqliteConnection;

use super::AuthService;

/// What survives a password change. A reset keeps nothing.
#[derive(Debug, Default)]
pub(crate) struct Keep<'a> {
	pub session_hash: Option<&'a str>,
	pub ip: Option<&'a str>,
	pub tokens_and_keys: bool,
}

impl AuthService {
	/// Stores the new password and ends everything the old one could have given someone access to.
	pub(crate) async fn replace_password(
		&self,
		conn: &mut SqliteConnection,
		user_id: UserId,
		password_hash: &str,
		keep: Keep<'_>,
	) -> Result<bool> {
		let updated = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
			.bind(password_hash)
			.bind(user_id)
			.execute(&mut *conn)
			.await?;
		if updated.rows_affected() == 0 {
			return Ok(false);
		}
		sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash <> ?")
			.bind(user_id)
			.bind(keep.session_hash.unwrap_or_default())
			.execute(&mut *conn)
			.await?;
		sqlx::query("DELETE FROM user_trusted_ips WHERE user_id = ? AND ip <> ?")
			.bind(user_id)
			.bind(keep.ip.unwrap_or_default())
			.execute(&mut *conn)
			.await?;
		if !keep.tokens_and_keys {
			for table in ["api_tokens", "ssh_keys", "user_passkeys", "user_sso_identities"] {
				let sql = format!("DELETE FROM {table} WHERE user_id = ?");
				sqlx::query(sqlx::AssertSqlSafe(sql)).bind(user_id).execute(&mut *conn).await?;
			}
		}
		for table in ["password_resets", "email_verification_codes"] {
			let sql = format!("UPDATE {table} SET used_at = unixepoch() WHERE user_id = ? AND used_at IS NULL");
			sqlx::query(sqlx::AssertSqlSafe(sql)).bind(user_id).execute(&mut *conn).await?;
		}
		Ok(true)
	}
}
