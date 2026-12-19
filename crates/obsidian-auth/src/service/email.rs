use obsidian_common::{CommonError, Result, UserId};
use sqlx::SqliteConnection;

use super::conflicts::{EMAIL_TAKEN, taken};
use super::{AuthService, validate};
use crate::{generate_code, hash_token};

const CODE_TTL_SECS: i64 = 30 * 60;
const MAX_FAILURES: i64 = 5;

#[derive(Debug)]
pub enum EmailChange {
	Saved,
	/// The account keeps its current address until the code emailed to the new one is confirmed.
	VerificationRequired(EmailVerification),
}

/// The route must email `code` to `to`; the code is never returned to the client.
#[derive(Debug, Clone)]
pub struct EmailVerification {
	pub to: String,
	pub code: String,
}

#[derive(sqlx::FromRow)]
struct Pending {
	id: i64,
	email: String,
	code_hash: String,
	failures: i64,
	expired: bool,
}

impl AuthService {
	/// Without a way to send mail (`can_verify` false) the address is stored unconfirmed. With one, a confirmed address
	/// cannot be taken, and an unconfirmed one moves to this account only once the code proves who owns it.
	pub async fn update_email(
		&self,
		user_id: UserId,
		password: &str,
		email: Option<&str>,
		can_verify: bool,
	) -> Result<EmailChange> {
		if !self.verify_user_password(user_id, password).await? {
			return Err(CommonError::Invalid("password is incorrect".into()));
		}
		let email = validate::normalize_email(email)?;
		let mut tx = self.pool().begin().await?;
		let current: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = ?")
			.bind(user_id)
			.fetch_one(&mut *tx)
			.await?;
		cancel_pending(&mut tx, user_id).await?;
		let Some(email) = email else {
			sqlx::query("UPDATE users SET email = NULL, email_verified_at = NULL WHERE id = ?")
				.bind(user_id)
				.execute(&mut *tx)
				.await?;
			tx.commit().await?;
			self.record_event(Some(user_id), "email_removed", None, None).await?;
			return Ok(EmailChange::Saved);
		};
		if current.is_some_and(|current| current.eq_ignore_ascii_case(&email)) {
			sqlx::query("UPDATE users SET email = ? WHERE id = ?")
				.bind(&email)
				.bind(user_id)
				.execute(&mut *tx)
				.await?;
			tx.commit().await?;
			return Ok(EmailChange::Saved);
		}
		let holder = holder(&mut tx, &email, user_id).await?;
		if !can_verify {
			if holder.is_some() {
				return Err(CommonError::Conflict(EMAIL_TAKEN.into()));
			}
			sqlx::query("UPDATE users SET email = ?, email_verified_at = NULL WHERE id = ?")
				.bind(&email)
				.bind(user_id)
				.execute(&mut *tx)
				.await
				.map_err(taken)?;
			tx.commit().await?;
			self.record_event(Some(user_id), "email_changed", None, None).await?;
			return Ok(EmailChange::Saved);
		}
		if holder.is_some_and(|(_, verified)| verified) {
			return Err(CommonError::Conflict(EMAIL_TAKEN.into()));
		}
		let code = issue(&mut tx, user_id, &email).await?;
		tx.commit().await?;
		self.record_event(Some(user_id), "email_change_requested", None, None).await?;
		Ok(EmailChange::VerificationRequired(EmailVerification { to: email, code }))
	}

	/// Sends a fresh code for the address awaiting confirmation, or for the current address when it is unconfirmed.
	pub async fn request_email_verification(&self, user_id: UserId) -> Result<EmailVerification> {
		let mut tx = self.pool().begin().await?;
		let pending = pending(&mut tx, user_id).await?.map(|pending| pending.email);
		let target = match pending {
			Some(email) => Some(email),
			None => sqlx::query_scalar("SELECT email FROM users WHERE id = ? AND email_verified_at IS NULL")
				.bind(user_id)
				.fetch_optional(&mut *tx)
				.await?
				.flatten(),
		};
		let Some(email) = target else {
			return Err(CommonError::Invalid("there is no email address to confirm".into()));
		};
		if holder(&mut tx, &email, user_id).await?.is_some_and(|(_, verified)| verified) {
			return Err(CommonError::Conflict(EMAIL_TAKEN.into()));
		}
		let code = issue(&mut tx, user_id, &email).await?;
		tx.commit().await?;
		Ok(EmailVerification { to: email, code })
	}

	pub async fn confirm_email(&self, user_id: UserId, code: &str) -> Result<()> {
		let mut tx = self.pool().begin().await?;
		let Some(pending) = pending(&mut tx, user_id).await? else {
			return Err(CommonError::Invalid("no address is waiting for confirmation".into()));
		};
		if pending.expired || pending.failures >= MAX_FAILURES {
			return Err(CommonError::Invalid("the code has expired; send a new one".into()));
		}
		if hash_token(code.trim()) != pending.code_hash {
			sqlx::query("UPDATE email_verifications SET failures = failures + 1 WHERE id = ?")
				.bind(pending.id)
				.execute(&mut *tx)
				.await?;
			tx.commit().await?;
			self.record_event(Some(user_id), "email_confirmation_failed", None, None).await?;
			return Err(CommonError::Invalid("invalid confirmation code".into()));
		}
		let released = match holder(&mut tx, &pending.email, user_id).await? {
			Some((_, true)) => return Err(CommonError::Conflict(EMAIL_TAKEN.into())),
			Some((other, false)) => {
				sqlx::query("UPDATE users SET email = NULL, email_verified_at = NULL WHERE id = ?")
					.bind(other)
					.execute(&mut *tx)
					.await?;
				Some(other)
			}
			None => None,
		};
		sqlx::query("UPDATE users SET email = ?, email_verified_at = unixepoch() WHERE id = ?")
			.bind(&pending.email)
			.bind(user_id)
			.execute(&mut *tx)
			.await
			.map_err(taken)?;
		sqlx::query("UPDATE email_verifications SET used_at = unixepoch() WHERE id = ?")
			.bind(pending.id)
			.execute(&mut *tx)
			.await?;
		tx.commit().await?;
		self.record_event(Some(user_id), "email_verified", None, None).await?;
		if let Some(other) = released {
			self.record_event(Some(other), "email_released", None, None).await?;
			let body = format!(
				"{} was never confirmed on your account, and another account has now confirmed it, so it was removed from yours.",
				pending.email
			);
			self.notify(other, "security", "Email address removed", &body).await?;
		}
		Ok(())
	}

	pub async fn cancel_email_change(&self, user_id: UserId) -> Result<()> {
		let mut conn = self.pool().acquire().await?;
		cancel_pending(&mut conn, user_id).await
	}

	pub(super) async fn mark_email_verified(&self, user_id: UserId) -> Result<()> {
		sqlx::query("UPDATE users SET email_verified_at = unixepoch() WHERE id = ? AND email_verified_at IS NULL")
			.bind(user_id)
			.execute(self.pool())
			.await?;
		Ok(())
	}
}

async fn holder(conn: &mut SqliteConnection, email: &str, except: UserId) -> Result<Option<(UserId, bool)>> {
	Ok(sqlx::query_as(
		"SELECT id, email_verified_at IS NOT NULL FROM users WHERE email = ? COLLATE NOCASE AND id <> ?",
	)
	.bind(email)
	.bind(except)
	.fetch_optional(conn)
	.await?)
}

async fn pending(conn: &mut SqliteConnection, user_id: UserId) -> Result<Option<Pending>> {
	Ok(sqlx::query_as(
		"SELECT id, email, code_hash, failures, expires_at <= unixepoch() AS expired FROM email_verifications \
		 WHERE user_id = ? AND used_at IS NULL ORDER BY id DESC LIMIT 1",
	)
	.bind(user_id)
	.fetch_optional(conn)
	.await?)
}

async fn cancel_pending(conn: &mut SqliteConnection, user_id: UserId) -> Result<()> {
	sqlx::query("UPDATE email_verifications SET used_at = unixepoch() WHERE user_id = ? AND used_at IS NULL")
		.bind(user_id)
		.execute(conn)
		.await?;
	Ok(())
}

async fn issue(conn: &mut SqliteConnection, user_id: UserId, email: &str) -> Result<String> {
	cancel_pending(conn, user_id).await?;
	let code = generate_code();
	sqlx::query("INSERT INTO email_verifications (user_id, email, code_hash, expires_at) VALUES (?, ?, ?, unixepoch() + ?)")
		.bind(user_id)
		.bind(email)
		.bind(hash_token(&code))
		.bind(CODE_TTL_SECS)
		.execute(&mut *conn)
		.await?;
	Ok(code)
}
