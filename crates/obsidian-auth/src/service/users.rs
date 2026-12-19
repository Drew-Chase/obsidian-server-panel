use obsidian_common::{CommonError, Result, UserId};

use super::conflicts::taken;
use super::revoke::Keep;
use super::{AuthService, default_instance_limit, insert_user, offload, profile_select, validate};
use crate::{NewUser, UserProfile, UserUpdate, hash_password};

const LAST_ADMIN: &str = "cannot remove the last administrator";

impl AuthService {
	pub async fn list_users(&self) -> Result<Vec<UserProfile>> {
		Ok(sqlx::query_as(profile_select!("ORDER BY id")).fetch_all(self.pool()).await?)
	}

	pub async fn create_user(&self, actor: UserId, user: &NewUser) -> Result<UserProfile> {
		validate::password(&user.password)?;
		let password = user.password.clone();
		let hash = offload(move || hash_password(&password)).await??;
		let mut tx = self.pool().begin().await?;
		let id = insert_user(
			&mut tx,
			user,
			&hash,
			user.is_admin,
			default_instance_limit(user.instance_limit),
		)
		.await?;
		tx.commit().await?;
		self.record_event(Some(actor), "user_created", None, Some(&user.username))
			.await?;
		self.profile(id).await
	}

	pub async fn update_user(&self, actor: UserId, id: UserId, update: &UserUpdate) -> Result<UserProfile> {
		let (username, profile) = self.apply_user_update(id, update).await?;
		self.record_event(Some(actor), "user_updated", None, Some(&username)).await?;
		Ok(profile)
	}

	/// Applies an update without recording who made it. Returns the username before the update and the new profile.
	pub(crate) async fn apply_user_update(&self, id: UserId, update: &UserUpdate) -> Result<(String, UserProfile)> {
		let current = self.profile(id).await?;
		let is_admin = update.is_admin.unwrap_or(current.is_admin);
		if current.is_admin && !is_admin {
			self.ensure_other_admin(id).await?;
		}
		if is_admin && !current.is_admin && current.suspended_at.is_some() {
			return Err(CommonError::Conflict("lift the suspension before making this account an administrator".into()));
		}
		let email = match &update.email {
			Some(email) => validate::normalize_email(Some(email))?,
			None => current.email.clone(),
		};
		let same_address = matches!((&email, &current.email), (Some(new), Some(old)) if new.eq_ignore_ascii_case(old));
		let instance_limit = update
			.instance_limit
			.map_or(current.instance_limit, |limit| limit.max(0));
		sqlx::query(
			"UPDATE users SET email = ?, email_verified_at = CASE WHEN ? THEN email_verified_at END, \
			 is_admin = ?, instance_limit = ? WHERE id = ?",
		)
		.bind(email)
		.bind(same_address)
		.bind(is_admin)
		.bind(instance_limit)
		.bind(id)
		.execute(self.pool())
		.await
		.map_err(taken)?;
		Ok((current.username, self.profile(id).await?))
	}

	/// Admin-initiated reset. Signs the user out everywhere and revokes their API tokens.
	pub async fn set_user_password(&self, actor: UserId, id: UserId, password: &str) -> Result<()> {
		let hash = self.hash_new_password(password).await?;
		let mut tx = self.pool().begin().await?;
		if !self.replace_password(&mut tx, id, &hash, Keep::default()).await? {
			return Err(CommonError::NotFound(format!("user {id}")));
		}
		tx.commit().await?;
		self.record_event(Some(id), "password_reset_by_admin", None, None).await?;
		if actor != id {
			let username = self.profile(id).await?.username;
			self.record_event(Some(actor), "password_replaced", None, Some(&username)).await?;
		}
		Ok(())
	}

	pub async fn delete_user(&self, actor: UserId, id: UserId) -> Result<()> {
		if actor == id {
			return Err(CommonError::Conflict("you cannot delete your own account".into()));
		}
		let username = self.remove_user(id).await?;
		self.record_event(Some(actor), "user_deleted", None, Some(&username)).await
	}

	/// Deletes an account that owns no servers and is not the last administrator. Returns its username.
	pub(crate) async fn remove_user(&self, id: UserId) -> Result<String> {
		let owned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instances WHERE owner_id = ?")
			.bind(id)
			.fetch_one(self.pool())
			.await?;
		if owned > 0 {
			return Err(CommonError::Conflict(format!(
				"user owns {owned} instance(s); transfer or delete them first"
			)));
		}
		let profile = self.profile(id).await?;
		if profile.is_admin {
			self.ensure_other_admin(id).await?;
		}
		sqlx::query("DELETE FROM users WHERE id = ?")
			.bind(id)
			.execute(self.pool())
			.await?;
		Ok(profile.username)
	}

	async fn ensure_other_admin(&self, id: UserId) -> Result<()> {
		let others: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE is_admin = 1 AND id <> ?")
			.bind(id)
			.fetch_one(self.pool())
			.await?;
		if others == 0 {
			return Err(CommonError::Conflict(LAST_ADMIN.into()));
		}
		Ok(())
	}
}
