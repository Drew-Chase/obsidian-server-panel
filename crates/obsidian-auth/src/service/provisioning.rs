use obsidian_common::{CommonError, Result, UserId};
use serde::Deserialize;
use serde_json::json;
use utoipa::ToSchema;

use super::revoke::Keep;
use super::{AuthService, default_instance_limit, insert_user, offload_hash, profile_select, validate};
use crate::{NewUser, UserProfile, UserUpdate};

const EXTERNAL_ID_MAX_CHARS: usize = 128;

/// The account a billing system wants to exist. Sending the same spec again changes nothing.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AccountSpec {
	/// Used when the account is created. Later calls must send the same name, because usernames can't change.
	pub username: String,
	/// An empty string removes the address; omitted keeps it.
	#[serde(default)]
	pub email: Option<String>,
	/// Required to create the account unless single sign-on is on, in which case the user can sign in only through the provider
	/// until they set a password. Later calls replace it only when it differs, which signs the user out.
	#[serde(default)]
	pub password: Option<String>,
	/// How many servers the account may own. Omitted: the panel default when created, unchanged afterwards.
	#[serde(default)]
	pub instance_limit: Option<i64>,
}

#[derive(Debug)]
pub enum Provisioned {
	Created(UserProfile),
	Updated(UserProfile),
}

fn validate_external_id(external_id: &str) -> Result<()> {
	let valid = !external_id.is_empty()
		&& external_id.chars().count() <= EXTERNAL_ID_MAX_CHARS
		&& external_id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'));
	if valid {
		Ok(())
	} else {
		Err(CommonError::Invalid(format!(
			"the external id must be 1-{EXTERNAL_ID_MAX_CHARS} letters, digits or - _ . : @"
		)))
	}
}

impl AuthService {
	pub async fn user_by_external_id(&self, external_id: &str) -> Result<Option<UserProfile>> {
		validate_external_id(external_id)?;
		Ok(sqlx::query_as(profile_select!("WHERE external_id = ?"))
			.bind(external_id)
			.fetch_optional(self.pool())
			.await?)
	}

	/// Creates the account known to the billing system as `external_id`, or brings an existing one in line with `spec`.
	pub async fn provision_account(&self, external_id: &str, spec: &AccountSpec, by: &str) -> Result<Provisioned> {
		match self.user_by_external_id(external_id).await? {
			Some(current) => self.update_provisioned(current, spec, by).await.map(Provisioned::Updated),
			None => self.create_provisioned(external_id, spec, by).await.map(Provisioned::Created),
		}
	}

	async fn create_provisioned(&self, external_id: &str, spec: &AccountSpec, by: &str) -> Result<UserProfile> {
		let hash = match spec.password.as_deref() {
			Some(password) => {
				validate::password(password)?;
				offload_hash(password.to_owned()).await?
			}
			None if self.sso_button().await?.is_some() => String::new(),
			None => {
				return Err(CommonError::Invalid(
					"a password is required to create the account while single sign-on is off".into(),
				));
			}
		};
		let user = NewUser {
			username: spec.username.trim().to_owned(),
			email: spec.email.clone().filter(|email| !email.trim().is_empty()),
			password: String::new(),
			is_admin: false,
			instance_limit: spec.instance_limit,
		};
		let mut tx = self.pool().begin().await?;
		let id = insert_user(&mut tx, &user, &hash, false, default_instance_limit(spec.instance_limit)).await?;
		sqlx::query("UPDATE users SET external_id = ? WHERE id = ?")
			.bind(external_id)
			.bind(id)
			.execute(&mut *tx)
			.await
			.map_err(|error| match error.as_database_error() {
				Some(db) if db.is_unique_violation() => {
					CommonError::Conflict(format!("another account already has the external id {external_id}"))
				}
				_ => error.into(),
			})?;
		tx.commit().await?;
		let details = json!({ "by": by, "external_id": external_id }).to_string();
		self.record_event(Some(id), "account_provisioned", None, Some(&details)).await?;
		self.profile(id).await
	}

	async fn update_provisioned(&self, current: UserProfile, spec: &AccountSpec, by: &str) -> Result<UserProfile> {
		if !spec.username.trim().eq_ignore_ascii_case(&current.username) {
			return Err(CommonError::Conflict(format!(
				"this account is named {}, and usernames can't be changed",
				current.username
			)));
		}
		let update = UserUpdate { email: spec.email.clone(), is_admin: None, instance_limit: spec.instance_limit };
		let changed_email = spec.email.as_ref().is_some_and(|email| {
			let email = email.trim();
			current.email.as_deref().map_or(!email.is_empty(), |old| !old.eq_ignore_ascii_case(email))
		});
		let changed_limit = spec.instance_limit.is_some_and(|limit| limit.max(0) != current.instance_limit);
		let replaces_password = match spec.password.as_deref() {
			Some(password) => !self.verify_user_password(current.id, password).await?,
			None => false,
		};
		// A service token must not be able to take over an administrator through their password or reset email.
		if current.is_admin && (changed_email || replaces_password) {
			return Err(CommonError::Conflict(
				"this account is an administrator, so its email and password can't be changed through provisioning".into(),
			));
		}
		let new_hash = match spec.password.as_deref() {
			Some(password) if replaces_password => Some(self.hash_new_password(password).await?),
			_ => None,
		};
		let (_, profile) = self.apply_user_update(current.id, &update).await?;
		let changed_password = new_hash.is_some();
		if let Some(hash) = new_hash {
			let mut tx = self.pool().begin().await?;
			self.replace_password(&mut tx, current.id, &hash, Keep::default()).await?;
			tx.commit().await?;
		}
		if changed_email || changed_limit || changed_password {
			let details = json!({
				"by": by,
				"email": changed_email,
				"instance_limit": changed_limit,
				"password": changed_password,
			})
			.to_string();
			self.record_event(Some(current.id), "account_reprovisioned", None, Some(&details)).await?;
		}
		Ok(profile)
	}

	/// Deletes an account that owns no servers. Returns its username.
	pub async fn deprovision_account(&self, id: UserId, by: &str) -> Result<String> {
		let username = self.remove_user(id).await?;
		let details = json!({ "by": by, "username": username }).to_string();
		self.record_event(None, "account_deprovisioned", None, Some(&details)).await?;
		Ok(username)
	}
}

#[cfg(test)]
mod tests {
	use super::validate_external_id;

	#[test]
	fn external_ids_are_path_safe() {
		assert!(validate_external_id("whmcs:client-42").is_ok());
		assert!(validate_external_id("billing@7.1_a").is_ok());
		assert!(validate_external_id("").is_err());
		assert!(validate_external_id("a/b").is_err());
		assert!(validate_external_id("has space").is_err());
		assert!(validate_external_id(&"x".repeat(129)).is_err());
	}
}
