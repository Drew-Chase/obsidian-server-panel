use obsidian_auth::Role;
use obsidian_common::{CommonError, InstanceId, Result, UserId};

use crate::manager::InstanceManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transferred {
	pub previous_owner: UserId,
}

impl InstanceManager {
	/// Hands a server to `new_owner`. Its port, files and backups stay with it, and the new owner's
	/// instance limit applies from now on. The previous owner keeps access only as `keep_as`.
	pub async fn transfer(&self, id: InstanceId, new_owner: UserId, keep_as: Option<Role>) -> Result<Transferred> {
		let mut tx = self.db.pool().begin().await?;
		let previous_owner: UserId = sqlx::query_scalar("SELECT owner_id FROM instances WHERE id = ?")
			.bind(id)
			.fetch_optional(&mut *tx)
			.await?
			.ok_or_else(|| CommonError::NotFound(format!("instance {id}")))?;
		if previous_owner == new_owner {
			return Err(CommonError::Conflict("that user already owns this server".into()));
		}
		let (is_admin, limit): (bool, i64) = sqlx::query_as("SELECT is_admin, instance_limit FROM users WHERE id = ?")
			.bind(new_owner)
			.fetch_optional(&mut *tx)
			.await?
			.ok_or_else(|| CommonError::NotFound(format!("user {new_owner}")))?;
		if !is_admin {
			let owned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instances WHERE owner_id = ?")
				.bind(new_owner)
				.fetch_one(&mut *tx)
				.await?;
			if owned >= limit {
				return Err(CommonError::Conflict("that user has reached their instance limit".into()));
			}
		}
		sqlx::query("DELETE FROM instance_members WHERE instance_id = ? AND user_id = ?")
			.bind(id)
			.bind(new_owner)
			.execute(&mut *tx)
			.await?;
		sqlx::query("UPDATE instances SET owner_id = ?, updated_at = unixepoch() WHERE id = ?")
			.bind(new_owner)
			.bind(id)
			.execute(&mut *tx)
			.await?;
		if let Some(role) = keep_as {
			sqlx::query(
				"INSERT INTO instance_members (instance_id, user_id, role, permissions) VALUES (?, ?, ?, ?) \
				 ON CONFLICT (instance_id, user_id) DO UPDATE SET role = excluded.role, permissions = excluded.permissions",
			)
			.bind(id)
			.bind(previous_owner)
			.bind(role.as_str())
			.bind(i64::from(role.permissions().bits()))
			.execute(&mut *tx)
			.await?;
		}
		tx.commit().await?;
		Ok(Transferred { previous_owner })
	}
}
