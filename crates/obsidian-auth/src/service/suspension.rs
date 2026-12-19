use obsidian_common::{CommonError, Result, UserId};
use serde_json::json;

use super::AuthService;

const REASON_MAX_CHARS: usize = 500;

/// Trims a suspension reason, turning a blank one into `None`.
pub fn suspension_reason(reason: Option<&str>) -> Result<Option<String>> {
	let Some(reason) = reason.map(str::trim).filter(|reason| !reason.is_empty()) else {
		return Ok(None);
	};
	if reason.chars().count() > REASON_MAX_CHARS {
		return Err(CommonError::Invalid(format!("the reason must be at most {REASON_MAX_CHARS} characters")));
	}
	Ok(Some(reason.to_owned()))
}

impl AuthService {
	/// Suspends an account, or updates the reason of a suspended one. Returns true when it was not suspended before.
	/// Administrators are refused, because they could lift the suspension themselves.
	pub async fn suspend_user(&self, id: UserId, reason: Option<&str>, by: &str) -> Result<bool> {
		let reason = suspension_reason(reason)?;
		let current: Option<(bool, Option<i64>, Option<String>)> =
			sqlx::query_as("SELECT is_admin, suspended_at, suspension_reason FROM users WHERE id = ?")
				.bind(id)
				.fetch_optional(self.pool())
				.await?;
		let Some((is_admin, suspended_at, previous)) = current else {
			return Err(CommonError::NotFound(format!("user {id}")));
		};
		if is_admin {
			return Err(CommonError::Conflict(
				"administrators can't be suspended, because they could lift it themselves; remove their administrator rights first".into(),
			));
		}
		if suspended_at.is_some() && previous == reason {
			return Ok(false);
		}
		sqlx::query(
			"UPDATE users SET suspended_at = coalesce(suspended_at, unixepoch()), suspension_reason = ? WHERE id = ? AND is_admin = 0",
		)
		.bind(&reason)
		.bind(id)
		.execute(self.pool())
		.await?;
		let details = json!({ "by": by, "reason": reason }).to_string();
		self.record_event(Some(id), "account_suspended", None, Some(&details)).await?;
		Ok(suspended_at.is_none())
	}

	/// Lifts an account's suspension. Returns false when it was not suspended.
	pub async fn unsuspend_user(&self, id: UserId, by: &str) -> Result<bool> {
		let suspended: Option<bool> = sqlx::query_scalar("SELECT suspended_at IS NOT NULL FROM users WHERE id = ?")
			.bind(id)
			.fetch_optional(self.pool())
			.await?;
		match suspended {
			None => Err(CommonError::NotFound(format!("user {id}"))),
			Some(false) => Ok(false),
			Some(true) => {
				sqlx::query("UPDATE users SET suspended_at = NULL, suspension_reason = NULL WHERE id = ?")
					.bind(id)
					.execute(self.pool())
					.await?;
				let details = json!({ "by": by }).to_string();
				self.record_event(Some(id), "account_unsuspended", None, Some(&details)).await?;
				Ok(true)
			}
		}
	}
}
