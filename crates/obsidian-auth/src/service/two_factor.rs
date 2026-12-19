use obsidian_common::{CommonError, Result, UserId};

use super::AuthService;
use crate::{TWO_FACTOR_POLICY_KEY, TwoFactorPolicy};

impl AuthService {
	pub async fn two_factor_policy(&self) -> Result<TwoFactorPolicy> {
		let Some(stored) = self.setting(TWO_FACTOR_POLICY_KEY).await? else {
			return Ok(TwoFactorPolicy::default());
		};
		Ok(stored.parse().unwrap_or_else(|error| {
			tracing::warn!("{error}; treating two-factor as optional");
			TwoFactorPolicy::default()
		}))
	}

	/// `actor` is the administrator making the change; they must have two-factor themselves before they can require it,
	/// so the change cannot lock them into enrolment by surprise. Boot-time seeding from the environment passes `None`.
	pub async fn set_two_factor_policy(&self, actor: Option<UserId>, policy: TwoFactorPolicy) -> Result<()> {
		if let Some(actor) = actor {
			if self.two_factor_policy().await? == policy {
				return Ok(());
			}
			if policy.requires_enrollment() && !self.profile(actor).await?.totp_enabled {
				return Err(CommonError::Conflict(
					"turn on two-factor for your own account before requiring it for everyone".into(),
				));
			}
		}
		self.set_setting(TWO_FACTOR_POLICY_KEY, policy.as_str()).await?;
		if actor.is_some() {
			self.record_event(actor, "two_factor_policy_changed", None, Some(policy.as_str())).await?;
		}
		Ok(())
	}

	/// Asks for an authenticator code at every sign-in, trusted address or not.
	pub async fn set_totp_every_login(&self, user_id: UserId, enabled: bool) -> Result<()> {
		let updated = sqlx::query("UPDATE users SET totp_every_login = ? WHERE id = ? AND (totp_enabled = 1 OR ? = 0)")
			.bind(enabled)
			.bind(user_id)
			.bind(enabled)
			.execute(self.pool())
			.await?;
		if updated.rows_affected() == 0 {
			return Err(CommonError::Invalid("turn on two-factor authentication first".into()));
		}
		let kind = if enabled { "totp_every_login_on" } else { "totp_every_login_off" };
		self.record_event(Some(user_id), kind, None, None).await
	}
}
