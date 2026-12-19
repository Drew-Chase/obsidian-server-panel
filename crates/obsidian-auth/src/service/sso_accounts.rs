use obsidian_common::{CommonError, Result, UserId};

use super::sso::{SsoError, SsoFailure, identity_details};
use super::{AuthService, default_instance_limit, validate};
use crate::oidc::{AccountCreation, AccountMatching, OidcConfig, SsoIdentity};

const USERNAME_MAX: usize = 32;
const USERNAME_MIN: usize = 3;
const FALLBACK_USERNAME: &str = "user";
const MAX_SUFFIX: u32 = 999;

fn taken(detail: &str) -> SsoError {
	SsoError::new(SsoFailure::Taken, detail)
}

impl AuthService {
	/// The panel account a verified provider identity signs in to: the one connected to it, else one the matching rule
	/// finds, else a new one when the provider may create accounts.
	pub(crate) async fn sso_user(&self, config: &OidcConfig, identity: &SsoIdentity) -> Result<UserId, SsoError> {
		if let Some(user_id) = self.touch_identity(identity).await? {
			return Ok(user_id);
		}
		if let Some((user_id, is_admin)) = self.matching_account(config.matching, identity).await? {
			if is_admin {
				return Err(SsoError::new(SsoFailure::AdminAccount, "the matching account is an administrator"));
			}
			self.connect_identity(user_id, identity).await?;
			return Ok(user_id);
		}
		if config.account_creation == AccountCreation::Automatic {
			return Ok(self.create_sso_account(config, identity).await?);
		}
		Err(SsoError::new(SsoFailure::NoAccount, "no panel account matches this provider account"))
	}

	/// Connects the provider account to a user who started the connection while signed in.
	pub(crate) async fn link_signed_in(&self, user_id: UserId, identity: &SsoIdentity) -> Result<(), SsoError> {
		match self.touch_identity(identity).await? {
			Some(owner) if owner == user_id => Ok(()),
			Some(_) => Err(taken("this provider account is connected to another panel account")),
			None => self.connect_identity(user_id, identity).await,
		}
	}

	async fn touch_identity(&self, identity: &SsoIdentity) -> Result<Option<UserId>> {
		Ok(sqlx::query_scalar(
			"UPDATE user_sso_identities SET last_used_at = unixepoch(), email = coalesce(?, email) \
			 WHERE issuer = ? AND subject = ? RETURNING user_id",
		)
		.bind(&identity.email)
		.bind(&identity.issuer)
		.bind(&identity.subject)
		.fetch_optional(self.pool())
		.await?)
	}

	async fn matching_account(&self, matching: AccountMatching, identity: &SsoIdentity) -> Result<Option<(UserId, bool)>> {
		let (sql, value) = match matching {
			AccountMatching::None => return Ok(None),
			AccountMatching::Email => match identity.email.as_deref() {
				Some(email) if identity.email_verified => ("SELECT id, is_admin FROM users WHERE email = ? COLLATE NOCASE", email),
				_ => return Ok(None),
			},
			AccountMatching::Username => match identity.username.as_deref() {
				Some(username) => ("SELECT id, is_admin FROM users WHERE username = ? COLLATE NOCASE", username),
				None => return Ok(None),
			},
			AccountMatching::ExternalId => ("SELECT id, is_admin FROM users WHERE external_id = ?", identity.subject.as_str()),
		};
		Ok(sqlx::query_as(sql).bind(value.trim()).fetch_optional(self.pool()).await?)
	}

	async fn connect_identity(&self, user_id: UserId, identity: &SsoIdentity) -> Result<(), SsoError> {
		sqlx::query(
			"INSERT INTO user_sso_identities (user_id, issuer, subject, email, last_used_at) VALUES (?, ?, ?, ?, unixepoch())",
		)
		.bind(user_id)
		.bind(&identity.issuer)
		.bind(&identity.subject)
		.bind(&identity.email)
		.execute(self.pool())
		.await
		.map_err(|error| match error.as_database_error() {
			Some(db) if db.is_unique_violation() => {
				taken("this panel account is already connected to a different account at the provider")
			}
			_ => SsoError::from(CommonError::from(error)),
		})?;
		self.record_event(Some(user_id), "sso_linked", None, Some(&identity_details(identity))).await?;
		Ok(())
	}

	async fn create_sso_account(&self, config: &OidcConfig, identity: &SsoIdentity) -> Result<UserId> {
		let email = self.usable_email(identity).await?;
		let mut tx = self.pool().begin().await?;
		let mut created = None;
		for username in username_candidates(identity) {
			let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE username = ? COLLATE NOCASE)")
				.bind(&username)
				.fetch_one(&mut *tx)
				.await?;
			if taken {
				continue;
			}
			let id: UserId = sqlx::query_scalar(
				"INSERT INTO users (username, email, email_verified_at, password_hash, is_admin, instance_limit) \
				 VALUES (?, ?, CASE WHEN ? IS NULL THEN NULL ELSE unixepoch() END, '', 0, ?) RETURNING id",
			)
			.bind(&username)
			.bind(&email)
			.bind(&email)
			.bind(default_instance_limit(None))
			.fetch_one(&mut *tx)
			.await
			.map_err(super::conflicts::taken)?;
			created = Some((id, username));
			break;
		}
		let Some((id, username)) = created else {
			return Err(CommonError::Conflict("no free username was found for the new account".into()));
		};
		sqlx::query(
			"INSERT INTO user_sso_identities (user_id, issuer, subject, email, last_used_at) VALUES (?, ?, ?, ?, unixepoch())",
		)
		.bind(id)
		.bind(&identity.issuer)
		.bind(&identity.subject)
		.bind(&identity.email)
		.execute(&mut *tx)
		.await?;
		tx.commit().await?;
		self.record_event(Some(id), "account_created_by_sso", None, Some(&identity_details(identity))).await?;
		let body = format!("{username} was created by a first sign-in through {}.", config.name);
		self.notify_admins("security", "New account from single sign-on", &body).await?;
		Ok(id)
	}

	/// The provider's address when it is verified, valid and not used by another account.
	async fn usable_email(&self, identity: &SsoIdentity) -> Result<Option<String>> {
		let Some(email) = identity.email.as_deref().map(str::trim).filter(|_| identity.email_verified) else {
			return Ok(None);
		};
		if validate::email(email).is_err() {
			return Ok(None);
		}
		let used: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = ? COLLATE NOCASE)")
			.bind(email)
			.fetch_one(self.pool())
			.await?;
		Ok((!used).then(|| email.to_owned()))
	}
}

/// Usernames to try for a new account, best first: the provider's username, the email's local part, the name, then
/// numbered variants of the first usable one.
fn username_candidates(identity: &SsoIdentity) -> impl Iterator<Item = String> {
	let base = [
		identity.username.as_deref(),
		identity.email.as_deref().and_then(|email| email.split('@').next()),
		identity.name.as_deref(),
	]
	.into_iter()
	.flatten()
	.find_map(sanitize_username)
	.unwrap_or_else(|| FALLBACK_USERNAME.to_owned());
	let numbered = base.clone();
	std::iter::once(base).chain((2..=MAX_SUFFIX).map(move |n| {
		let suffix = n.to_string();
		let mut stem = numbered.clone();
		stem.truncate(USERNAME_MAX - suffix.len());
		stem + &suffix
	}))
}

fn sanitize_username(raw: &str) -> Option<String> {
	let mut name: String = raw
		.trim()
		.chars()
		.filter_map(|c| match c {
			c if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') => Some(c.to_ascii_lowercase()),
			c if c.is_whitespace() => Some('.'),
			_ => None,
		})
		.collect();
	name = name.trim_matches(|c| matches!(c, '_' | '-' | '.')).to_owned();
	name.truncate(USERNAME_MAX);
	(name.len() >= USERNAME_MIN && validate::username(&name).is_ok()).then_some(name)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn sanitizes_provider_names() {
		assert_eq!(sanitize_username("Jane Doe").as_deref(), Some("jane.doe"));
		assert_eq!(sanitize_username("  _drew-chase_ ").as_deref(), Some("drew-chase"));
		assert_eq!(sanitize_username("Zoë"), None);
		assert_eq!(sanitize_username("Zoë Smith").as_deref(), Some("zo.smith"));
		assert_eq!(sanitize_username("ab"), None);
		assert_eq!(sanitize_username("日本語"), None);
		assert_eq!(sanitize_username(&"a".repeat(40)).map(|n| n.len()), Some(USERNAME_MAX));
	}

	#[test]
	fn candidates_fall_back_in_order() {
		let identity = SsoIdentity {
			username: Some("x".into()),
			email: Some("Jane.Doe@example.com".into()),
			name: Some("Jane".into()),
			..SsoIdentity::default()
		};
		let names: Vec<String> = username_candidates(&identity).take(3).collect();
		assert_eq!(names, ["jane.doe", "jane.doe2", "jane.doe3"]);
		let unnamed: Vec<String> = username_candidates(&SsoIdentity::default()).take(2).collect();
		assert_eq!(unnamed, [FALLBACK_USERNAME, "user2"]);
		let long = SsoIdentity { username: Some("a".repeat(32)), ..SsoIdentity::default() };
		let numbered = username_candidates(&long).nth(998).unwrap();
		assert_eq!(numbered.len(), USERNAME_MAX);
		assert!(numbered.ends_with("999"));
	}
}
