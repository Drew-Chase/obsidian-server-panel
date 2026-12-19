use std::sync::Arc;

use obsidian_common::{CommonError, Result, UserId};
use webauthn_rs::prelude::{
	CreationChallengeResponse, Passkey, PublicKeyCredential, RegisterPublicKeyCredential,
	RequestChallengeResponse, Uuid,
};
use webauthn_rs_proto::ResidentKeyRequirement;

use super::AuthService;
use crate::passkey::{Registration, RelyingParty};
use crate::{AuthUser, ClientInfo, PasskeyInfo, UserProfile, generate_token};

const NAME_MAX_CHARS: usize = 64;
const PASSKEYS_PER_USER: usize = 20;
const DEFAULT_NAME: &str = "Passkey";
const EXPIRED: &str = "the passkey prompt expired, try again";
const SIGN_IN_FAILED: &str = "this passkey could not sign you in";

#[derive(sqlx::FromRow)]
struct StoredPasskey {
	id: i64,
	user_id: UserId,
	passkey: String,
}

impl AuthService {
	/// Starts adding a passkey. The returned id must come back with the browser's answer.
	pub async fn begin_passkey_registration(
		&self,
		rp: &RelyingParty,
		user: &AuthUser,
	) -> Result<(String, CreationChallengeResponse)> {
		let handle = self.passkey_handle(user.id).await?;
		let existing: Vec<String> = sqlx::query_scalar("SELECT credential_id FROM user_passkeys WHERE user_id = ?")
			.bind(user.id)
			.fetch_all(self.pool())
			.await?;
		if existing.len() >= PASSKEYS_PER_USER {
			return Err(CommonError::Invalid(format!("at most {PASSKEYS_PER_USER} passkeys per account")));
		}
		let exclude = existing
			.iter()
			.filter_map(|id| hex::decode(id).ok())
			.collect();
		let (mut options, state) = rp
			.webauthn
			.start_passkey_registration(handle, &user.username, &user.username, Some(exclude))
			.map_err(|e| CommonError::Other(format!("could not start the passkey prompt: {e}")))?;
		if let Some(selection) = options.public_key.authenticator_selection.as_mut() {
			selection.resident_key = Some(ResidentKeyRequirement::Required);
			selection.require_resident_key = true;
		}
		let ceremony = generate_token();
		let pending = Registration { user_id: user.id, rp_id: rp.id().to_owned(), state };
		self.ceremonies.registrations.insert(ceremony.clone(), Arc::new(pending)).await;
		Ok((ceremony, options))
	}

	pub async fn finish_passkey_registration(
		&self,
		rp: &RelyingParty,
		user_id: UserId,
		ceremony: &str,
		name: &str,
		credential: &RegisterPublicKeyCredential,
	) -> Result<PasskeyInfo> {
		let pending = self
			.ceremonies
			.registrations
			.remove(ceremony)
			.await
			.filter(|pending| pending.user_id == user_id && pending.rp_id == rp.id())
			.ok_or_else(|| CommonError::Invalid(EXPIRED.into()))?;
		if credential.extensions.cred_props.as_ref().is_some_and(|props| props.rk == Some(false)) {
			return Err(CommonError::Invalid(
				"this security key can't store a passkey for sign-in. Use a device or password manager that supports passkeys"
					.into(),
			));
		}
		let passkey = rp
			.webauthn
			.finish_passkey_registration(credential, &pending.state)
			.map_err(|e| CommonError::Invalid(format!("the passkey could not be verified: {e}")))?;
		let name = passkey_name(name)?;
		let mut tx = self.pool().begin().await?;
		let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_passkeys WHERE user_id = ?")
			.bind(user_id)
			.fetch_one(&mut *tx)
			.await?;
		if count as usize >= PASSKEYS_PER_USER {
			return Err(CommonError::Invalid(format!("at most {PASSKEYS_PER_USER} passkeys per account")));
		}
		let info: PasskeyInfo = sqlx::query_as(
			"INSERT INTO user_passkeys (user_id, credential_id, name, rp_id, passkey) VALUES (?, ?, ?, ?, ?) \
			 RETURNING id, name, rp_id, created_at, last_used_at",
		)
		.bind(user_id)
		.bind(hex::encode(passkey.cred_id()))
		.bind(&name)
		.bind(rp.id())
		.bind(serde_json::to_string(&passkey)?)
		.fetch_one(&mut *tx)
		.await
		.map_err(|error| match error.as_database_error() {
			Some(db) if db.is_unique_violation() => CommonError::Conflict("this passkey is already added".into()),
			_ => error.into(),
		})?;
		tx.commit().await?;
		self.record_event(Some(user_id), "passkey_added", None, Some(&name)).await?;
		Ok(info)
	}

	pub async fn list_passkeys(&self, user_id: UserId) -> Result<Vec<PasskeyInfo>> {
		Ok(sqlx::query_as(
			"SELECT id, name, rp_id, created_at, last_used_at FROM user_passkeys WHERE user_id = ? ORDER BY id",
		)
		.bind(user_id)
		.fetch_all(self.pool())
		.await?)
	}

	pub async fn delete_passkey(&self, user_id: UserId, id: i64) -> Result<()> {
		let name: Option<String> = sqlx::query_scalar("DELETE FROM user_passkeys WHERE id = ? AND user_id = ? RETURNING name")
			.bind(id)
			.bind(user_id)
			.fetch_optional(self.pool())
			.await?;
		let Some(name) = name else {
			return Err(CommonError::NotFound(format!("passkey {id}")));
		};
		self.record_event(Some(user_id), "passkey_removed", None, Some(&name)).await
	}

	/// Starts a sign-in where the browser offers whichever passkey the user picks, so no username is needed.
	pub async fn begin_passkey_sign_in(&self, rp: &RelyingParty) -> Result<(String, RequestChallengeResponse)> {
		let (mut options, state) = rp
			.webauthn
			.start_discoverable_authentication()
			.map_err(|e| CommonError::Other(format!("could not start the passkey prompt: {e}")))?;
		options.mediation = None;
		let ceremony = generate_token();
		self.ceremonies.sign_ins.insert(ceremony.clone(), Arc::new(state)).await;
		Ok((ceremony, options))
	}

	/// A passkey verifies the user on the device, so it stands in for both the password and the second factor.
	pub async fn finish_passkey_sign_in(
		&self,
		rp: &RelyingParty,
		ceremony: &str,
		credential: &PublicKeyCredential,
		client: &ClientInfo,
	) -> Result<(String, UserProfile)> {
		let state = self
			.ceremonies
			.sign_ins
			.remove(ceremony)
			.await
			.ok_or_else(|| CommonError::Unauthorized(EXPIRED.into()))?;
		let stored = match rp.webauthn.identify_discoverable_authentication(credential) {
			Ok((handle, credential_id)) => self.stored_passkey(handle, credential_id).await?,
			Err(_) => None,
		};
		let Some(stored) = stored else {
			self.record_event(None, "login_failed", Some(&client.ip), Some("passkey")).await?;
			return Err(CommonError::Unauthorized(
				"this passkey isn't registered with this panel. Sign in with your password".into(),
			));
		};
		let mut passkey: Passkey = serde_json::from_str(&stored.passkey)?;
		let result = match rp
			.webauthn
			.finish_discoverable_authentication_v2(credential, Arc::unwrap_or_clone(state), &passkey)
		{
			Ok(result) => result,
			Err(error) => {
				tracing::debug!(%error, user_id = stored.user_id, "passkey sign-in rejected");
				self.record_event(Some(stored.user_id), "login_failed", Some(&client.ip), Some("passkey")).await?;
				return Err(CommonError::Unauthorized(SIGN_IN_FAILED.into()));
			}
		};
		let refreshed = match passkey.update_credential(&result) {
			Some(true) => Some(serde_json::to_string(&passkey)?),
			_ => None,
		};
		sqlx::query("UPDATE user_passkeys SET last_used_at = unixepoch(), passkey = coalesce(?, passkey) WHERE id = ?")
			.bind(refreshed)
			.bind(stored.id)
			.execute(self.pool())
			.await?;
		if !self.refresh_trusted_ip(stored.user_id, client).await? {
			self.trust_new_ip(stored.user_id, client, "passkey").await?;
		}
		let session_token = self.start_session(stored.user_id, client).await?;
		self.record_event(Some(stored.user_id), "login_success", Some(&client.ip), Some("passkey")).await?;
		Ok((session_token, self.profile(stored.user_id).await?))
	}

	async fn stored_passkey(&self, handle: Uuid, credential_id: &[u8]) -> Result<Option<StoredPasskey>> {
		Ok(sqlx::query_as(
			"SELECT p.id, p.user_id, p.passkey FROM user_passkeys p JOIN users u ON u.id = p.user_id \
			 WHERE p.credential_id = ? AND u.passkey_handle = ?",
		)
		.bind(hex::encode(credential_id))
		.bind(handle.to_string())
		.fetch_optional(self.pool())
		.await?)
	}

	/// The random id passkeys store for the account, so a sign-in names the user without revealing the username.
	async fn passkey_handle(&self, user_id: UserId) -> Result<Uuid> {
		sqlx::query("UPDATE users SET passkey_handle = ? WHERE id = ? AND passkey_handle IS NULL")
			.bind(Uuid::new_v4().to_string())
			.bind(user_id)
			.execute(self.pool())
			.await?;
		let handle: String = sqlx::query_scalar("SELECT passkey_handle FROM users WHERE id = ?")
			.bind(user_id)
			.fetch_one(self.pool())
			.await?;
		Uuid::parse_str(&handle).map_err(|e| CommonError::Other(format!("stored passkey handle is invalid: {e}")))
	}
}

fn passkey_name(name: &str) -> Result<String> {
	let name = name.trim();
	if name.chars().count() > NAME_MAX_CHARS {
		return Err(CommonError::Invalid(format!("passkey name must be at most {NAME_MAX_CHARS} characters")));
	}
	Ok(if name.is_empty() { DEFAULT_NAME.to_owned() } else { name.to_owned() })
}
