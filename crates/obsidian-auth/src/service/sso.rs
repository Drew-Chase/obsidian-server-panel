use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use moka::future::Cache;
use obsidian_common::{CommonError, Result, UserId};
use openidconnect::core::CoreProviderMetadata;

use super::AuthService;
use crate::oidc::{self, OIDC_SETTING, OidcCheck, OidcConfig, SsoIdentity};
use crate::{ClientInfo, SsoIdentityInfo, UserProfile, generate_token};

const FLOW_TTL: Duration = Duration::from_secs(10 * 60);
const PROVIDER_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_PENDING_FLOWS: u64 = 10_000;
const MAX_PROVIDERS: u64 = 8;

/// Why a single sign-on attempt ended. The code goes into the URL the browser is sent back to, never the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsoFailure {
	/// The attempt is unknown, expired or was started in another browser.
	Expired,
	Disabled,
	/// The provider refused or its answer did not verify.
	Provider,
	NoAccount,
	/// The match is an administrator, who must connect the provider in Account.
	AdminAccount,
	/// The provider account is already connected to another panel account.
	Taken,
	Failed,
}

impl SsoFailure {
	pub const fn code(self) -> &'static str {
		match self {
			Self::Expired => "expired",
			Self::Disabled => "disabled",
			Self::Provider => "provider",
			Self::NoAccount => "no_account",
			Self::AdminAccount => "admin_account",
			Self::Taken => "taken",
			Self::Failed => "failed",
		}
	}
}

#[derive(Debug)]
pub struct SsoError {
	pub failure: SsoFailure,
	/// The attempt was connecting the provider to a signed-in account rather than signing in.
	pub linking: bool,
	pub detail: String,
}

impl SsoError {
	pub(crate) fn new(failure: SsoFailure, detail: impl Into<String>) -> Self {
		Self { failure, linking: false, detail: detail.into() }
	}
}

impl From<CommonError> for SsoError {
	fn from(error: CommonError) -> Self {
		Self::new(SsoFailure::Failed, error.to_string())
	}
}

impl fmt::Display for SsoError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}: {}", self.failure.code(), self.detail)
	}
}

#[derive(Debug, Clone)]
pub enum SsoIntent {
	/// `next` is a path inside the panel to open afterwards.
	SignIn { next: String },
	Link { user_id: UserId },
}

/// Send the browser to `url`, and give it `binding` in a cookie so only this browser can finish the sign-in.
pub struct SsoStart {
	pub url: String,
	pub binding: String,
}

#[derive(Debug)]
pub enum SsoOutcome {
	SignedIn { session_token: String, user: Box<UserProfile>, next: String },
	Linked { user_id: UserId },
}

struct PendingSso {
	binding: blake3::Hash,
	intent: SsoIntent,
	config: OidcConfig,
	metadata: Arc<CoreProviderMetadata>,
	redirect_uri: String,
	pkce_verifier: String,
	nonce: String,
}

/// Sign-ins on their way through the provider, the providers' discovery documents, and the provider the environment pins.
#[derive(Clone)]
pub(crate) struct SsoState {
	flows: Cache<String, Arc<PendingSso>>,
	providers: Cache<String, Arc<CoreProviderMetadata>>,
	pinned: Arc<OnceLock<OidcConfig>>,
}

impl Default for SsoState {
	fn default() -> Self {
		Self {
			flows: Cache::builder().max_capacity(MAX_PENDING_FLOWS).time_to_live(FLOW_TTL).build(),
			providers: Cache::builder().max_capacity(MAX_PROVIDERS).time_to_live(PROVIDER_TTL).build(),
			pinned: Arc::default(),
		}
	}
}

impl fmt::Debug for SsoState {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("SsoState")
			.field("flows", &self.flows.entry_count())
			.field("pinned", &self.pinned.get().is_some())
			.finish()
	}
}

impl AuthService {
	/// Uses `config`, from the environment or config file, instead of the provider stored in the panel.
	pub fn pin_oidc(&self, config: OidcConfig) {
		if self.sso.pinned.set(config).is_err() {
			tracing::warn!("a single sign-on provider was already pinned");
		}
	}

	pub fn oidc_pinned(&self) -> bool {
		self.sso.pinned.get().is_some()
	}

	pub async fn oidc_config(&self) -> Result<Option<OidcConfig>> {
		match self.sso.pinned.get() {
			Some(config) => Ok(Some(config.clone())),
			None => self.secret_setting(OIDC_SETTING).await,
		}
	}

	/// The sign-in button's label while single sign-on is on.
	pub async fn sso_button(&self) -> Result<Option<String>> {
		Ok(self.oidc_config().await?.filter(|config| config.enabled).map(|config| config.name))
	}

	pub async fn save_oidc(&self, config: OidcConfig) -> Result<OidcConfig> {
		self.ensure_oidc_not_pinned()?;
		let stored: Option<OidcConfig> = self.secret_setting(OIDC_SETTING).await?;
		let config = config.keep_secret_from(stored.as_ref()).normalized()?;
		self.set_secret_setting(OIDC_SETTING, &config).await?;
		self.sso.providers.invalidate_all();
		Ok(config)
	}

	pub async fn remove_oidc(&self) -> Result<()> {
		self.ensure_oidc_not_pinned()?;
		self.delete_setting(OIDC_SETTING).await?;
		self.sso.providers.invalidate_all();
		Ok(())
	}

	fn ensure_oidc_not_pinned(&self) -> Result<()> {
		if self.oidc_pinned() {
			return Err(CommonError::Conflict(
				"OBSIDIAN_OIDC_* or the config file sets single sign-on, so it can't be changed here".into(),
			));
		}
		Ok(())
	}

	/// Reads the provider's discovery document fresh, for `candidate` or the provider in use.
	pub async fn check_oidc(&self, candidate: Option<OidcConfig>) -> Result<OidcCheck> {
		let config = match candidate {
			Some(candidate) => candidate.normalized()?,
			None => self.oidc_config().await?.ok_or_else(|| CommonError::Invalid("single sign-on is not set up".into()))?,
		};
		let metadata = oidc::discover(&config.issuer).await?;
		self.sso.providers.insert(config.issuer.clone(), Arc::new(metadata.clone())).await;
		Ok(OidcCheck::from_metadata(&metadata))
	}

	async fn provider(&self, issuer: &str) -> Result<Arc<CoreProviderMetadata>> {
		if let Some(metadata) = self.sso.providers.get(issuer).await {
			return Ok(metadata);
		}
		let metadata = Arc::new(oidc::discover(issuer).await?);
		self.sso.providers.insert(issuer.to_owned(), Arc::clone(&metadata)).await;
		Ok(metadata)
	}

	/// `redirect_uri` is the panel's callback under its public URL, and must be registered with the provider.
	pub async fn begin_sso(&self, redirect_uri: &str, intent: SsoIntent) -> Result<SsoStart> {
		let config = self
			.oidc_config()
			.await?
			.filter(|config| config.enabled)
			.ok_or_else(|| CommonError::Invalid("single sign-on is not set up".into()))?;
		let metadata = self.provider(&config.issuer).await?;
		if let SsoIntent::Link { user_id } = &intent
			&& self.linked_to(*user_id, metadata.issuer().as_str()).await?
		{
			return Err(CommonError::Conflict("your account is already connected to this provider".into()));
		}
		let authorization = oidc::authorize(&metadata, &config, redirect_uri)?;
		let binding = generate_token();
		let pending = PendingSso {
			binding: blake3::hash(binding.as_bytes()),
			intent,
			config,
			metadata: Arc::clone(&metadata),
			redirect_uri: redirect_uri.to_owned(),
			pkce_verifier: authorization.pkce_verifier,
			nonce: authorization.nonce,
		};
		self.sso.flows.insert(authorization.state, Arc::new(pending)).await;
		Ok(SsoStart { url: authorization.url, binding })
	}

	/// Forgets an attempt the provider ended with an error. Returns whether it was connecting an account.
	pub async fn abandon_sso(&self, state: &str) -> bool {
		self.sso
			.flows
			.remove(state)
			.await
			.is_some_and(|pending| matches!(pending.intent, SsoIntent::Link { .. }))
	}

	pub async fn finish_sso(
		&self,
		state: &str,
		code: &str,
		binding: Option<&str>,
		client: &ClientInfo,
	) -> std::result::Result<SsoOutcome, SsoError> {
		let pending = self
			.sso
			.flows
			.remove(state)
			.await
			.ok_or_else(|| SsoError::new(SsoFailure::Expired, "unknown or expired sign-in attempt"))?;
		let linking = matches!(pending.intent, SsoIntent::Link { .. });
		self.complete_sso(&pending, code, binding, client).await.map_err(|mut error| {
			error.linking = linking;
			error
		})
	}

	async fn complete_sso(
		&self,
		pending: &PendingSso,
		code: &str,
		binding: Option<&str>,
		client: &ClientInfo,
	) -> std::result::Result<SsoOutcome, SsoError> {
		if binding.is_none_or(|binding| blake3::hash(binding.as_bytes()) != pending.binding) {
			return Err(SsoError::new(SsoFailure::Expired, "the sign-in was started in another browser"));
		}
		let current = self.oidc_config().await?;
		let Some(config) = current.filter(|config| config.enabled && config.issuer == pending.config.issuer) else {
			return Err(SsoError::new(SsoFailure::Disabled, "single sign-on was turned off or changed"));
		};
		let identity = match oidc::identify(
			&pending.metadata,
			&pending.config,
			&pending.redirect_uri,
			code,
			&pending.pkce_verifier,
			&pending.nonce,
		)
		.await
		{
			Ok(identity) => identity,
			Err(error) => {
				// A rotated signing key fails verification, so the next attempt reads the keys again.
				self.sso.providers.invalidate(&pending.config.issuer).await;
				return Err(SsoError::new(SsoFailure::Provider, error.to_string()));
			}
		};
		match &pending.intent {
			SsoIntent::Link { user_id } => {
				self.link_signed_in(*user_id, &identity).await?;
				Ok(SsoOutcome::Linked { user_id: *user_id })
			}
			SsoIntent::SignIn { next } => {
				let user_id = match self.sso_user(&config, &identity).await {
					Ok(user_id) => user_id,
					Err(error) => {
						self.record_event(None, "login_failed", Some(&client.ip), Some("sso")).await?;
						return Err(error);
					}
				};
				let (session_token, user) = self.sign_in_sso(user_id, client).await?;
				Ok(SsoOutcome::SignedIn { session_token, user: Box::new(user), next: next.clone() })
			}
		}
	}

	/// The provider authenticated the user, so like a passkey it stands in for the password and the second factor.
	async fn sign_in_sso(&self, user_id: UserId, client: &ClientInfo) -> Result<(String, UserProfile)> {
		if !self.refresh_trusted_ip(user_id, client).await? {
			self.trust_new_ip(user_id, client, "sso").await?;
		}
		let session_token = self.start_session(user_id, client).await?;
		self.record_event(Some(user_id), "login_success", Some(&client.ip), Some("sso")).await?;
		Ok((session_token, self.profile(user_id).await?))
	}

	pub async fn sso_identities(&self, user_id: UserId) -> Result<Vec<SsoIdentityInfo>> {
		Ok(sqlx::query_as(
			"SELECT id, issuer, email, created_at, last_used_at FROM user_sso_identities WHERE user_id = ? ORDER BY id",
		)
		.bind(user_id)
		.fetch_all(self.pool())
		.await?)
	}

	/// Refuses to remove the last way into an account that has no password and no passkey.
	pub async fn unlink_sso(&self, user_id: UserId, id: i64) -> Result<()> {
		let mut tx = self.pool().begin().await?;
		let (has_password, others): (bool, i64) = sqlx::query_as(
			"SELECT password_hash <> '', \
			 (SELECT COUNT(*) FROM user_sso_identities WHERE user_id = users.id AND id <> ?) + \
			 (SELECT COUNT(*) FROM user_passkeys WHERE user_id = users.id) FROM users WHERE id = ?",
		)
		.bind(id)
		.bind(user_id)
		.fetch_one(&mut *tx)
		.await?;
		if !has_password && others == 0 {
			return Err(CommonError::Conflict(
				"set a password first, or this account could no longer sign in".into(),
			));
		}
		let issuer: Option<String> =
			sqlx::query_scalar("DELETE FROM user_sso_identities WHERE id = ? AND user_id = ? RETURNING issuer")
				.bind(id)
				.bind(user_id)
				.fetch_optional(&mut *tx)
				.await?;
		let Some(issuer) = issuer else {
			return Err(CommonError::NotFound(format!("single sign-on connection {id}")));
		};
		tx.commit().await?;
		self.record_event(Some(user_id), "sso_unlinked", None, Some(&issuer)).await
	}

	async fn linked_to(&self, user_id: UserId, issuer: &str) -> Result<bool> {
		Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_sso_identities WHERE user_id = ? AND issuer = ?)")
			.bind(user_id)
			.bind(issuer)
			.fetch_one(self.pool())
			.await?)
	}
}

pub(crate) fn identity_details(identity: &SsoIdentity) -> String {
	match &identity.email {
		Some(email) => format!("{} ({email})", identity.issuer),
		None => identity.issuer.clone(),
	}
}
