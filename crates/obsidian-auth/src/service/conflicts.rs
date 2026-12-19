use obsidian_common::{CommonError, Result};

use super::AuthService;
use crate::AccountConflict;

pub(crate) const EMAIL_TAKEN: &str = "email address is already in use";
const USERNAME_TAKEN: &str = "username is already taken";

pub(crate) fn taken(error: sqlx::Error) -> CommonError {
	match error.as_database_error() {
		Some(db) if db.is_unique_violation() && db.message().contains("users.email") => {
			CommonError::Conflict(EMAIL_TAKEN.into())
		}
		Some(db) if db.is_unique_violation() => CommonError::Conflict(USERNAME_TAKEN.into()),
		_ => error.into(),
	}
}

impl AuthService {
	/// Tells the affected users and every administrator about duplicates the unique-account migration resolved, once.
	/// Returns what was reported so the caller can log it.
	pub async fn report_account_conflicts(&self) -> Result<Vec<AccountConflict>> {
		let conflicts: Vec<AccountConflict> = sqlx::query_as(
			"SELECT id, user_id, kept_by, field, previous, replacement FROM account_conflicts \
			 WHERE reported_at IS NULL ORDER BY id",
		)
		.fetch_all(self.pool())
		.await?;
		for conflict in &conflicts {
			let (title, body) = describe(conflict);
			self.notify(conflict.user_id, "security", title, &body).await?;
			self.notify_admins_except(Some(conflict.user_id), "security", title, &body).await?;
			sqlx::query("UPDATE account_conflicts SET reported_at = unixepoch() WHERE id = ?")
				.bind(conflict.id)
				.execute(self.pool())
				.await?;
		}
		Ok(conflicts)
	}
}

fn describe(conflict: &AccountConflict) -> (&'static str, String) {
	let kept_by = conflict
		.kept_by
		.map_or_else(|| "an older account".to_owned(), |id| format!("account #{id}"));
	match conflict.replacement.as_deref() {
		Some(replacement) => (
			"Username changed",
			format!(
				"Usernames are now unique regardless of case. The username {} matched {kept_by}, so it was renamed to {replacement}. \
				 Sign in with the new name.",
				conflict.previous
			),
		),
		None => (
			"Email address removed",
			format!(
				"Each email address now belongs to one account. {} was also set on {kept_by}, so it was removed from account #{}. \
				 Add and confirm an address of your own under Settings, Account.",
				conflict.previous, conflict.user_id
			),
		),
	}
}
