mod http;
mod provider;

use std::fmt;

use obsidian_common::{CommonError, Result};
use serde::{Deserialize, Serialize};
use openidconnect::url::Url;
use utoipa::ToSchema;

pub(crate) use provider::{SsoIdentity, authorize, discover, identify};

pub const OIDC_SETTING: &str = "auth.oidc";
/// Where the provider sends the browser back to, under the panel's public URL.
pub const OIDC_CALLBACK_PATH: &str = "/api/v1/auth/oidc/callback";
const DEFAULT_NAME: &str = "Single sign-on";
const DEFAULT_SCOPES: &str = "email profile";
const NAME_MAX_CHARS: usize = 40;
const FIELD_MAX_BYTES: usize = 2048;

/// What happens when someone signs in through the provider and no panel account is connected to them yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountCreation {
	/// Only people who already have a panel account can sign in.
	#[default]
	ExistingOnly,
	/// A panel account is created for anyone the provider lets through.
	Automatic,
}

/// How a first sign-in finds the panel account it belongs to. Administrator accounts are never matched this way; they
/// connect the provider in Account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountMatching {
	/// Only accounts that connected the provider in Account.
	None,
	/// The address the provider says is verified equals the account's email.
	#[default]
	Email,
	/// The provider's `preferred_username` equals the username. Only safe when users can't pick their own name there.
	Username,
	/// The provider's subject equals the external id a billing system gave the account through provisioning.
	ExternalId,
}

/// An OpenID Connect provider users can sign in with.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct OidcConfig {
	#[serde(default = "enabled_by_default")]
	pub enabled: bool,
	/// Shown on the sign-in button, such as the provider's or the company's name.
	#[serde(default)]
	pub name: String,
	/// The issuer URL; `/.well-known/openid-configuration` under it must answer.
	#[serde(default)]
	pub issuer: String,
	#[serde(default)]
	pub client_id: String,
	/// Leave empty to keep the stored secret. Omit it entirely for a public client that relies on PKCE alone.
	#[serde(default)]
	pub client_secret: Option<String>,
	/// Scopes asked for besides `openid`, separated by spaces or commas.
	#[serde(default)]
	pub scopes: String,
	#[serde(default)]
	pub account_creation: AccountCreation,
	#[serde(default)]
	pub matching: AccountMatching,
}

fn enabled_by_default() -> bool {
	true
}

impl Default for OidcConfig {
	fn default() -> Self {
		Self {
			enabled: enabled_by_default(),
			name: String::new(),
			issuer: String::new(),
			client_id: String::new(),
			client_secret: None,
			scopes: String::new(),
			account_creation: AccountCreation::default(),
			matching: AccountMatching::default(),
		}
	}
}

impl fmt::Debug for OidcConfig {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("OidcConfig")
			.field("enabled", &self.enabled)
			.field("name", &self.name)
			.field("issuer", &self.issuer)
			.field("client_id", &self.client_id)
			.field("client_secret", &self.client_secret.as_ref().map(|_| "<redacted>"))
			.field("scopes", &self.scopes)
			.field("account_creation", &self.account_creation)
			.field("matching", &self.matching)
			.finish()
	}
}

/// The provider as the panel shows it, without the client secret.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OidcView {
	pub enabled: bool,
	pub name: String,
	pub issuer: String,
	pub client_id: String,
	pub client_secret_set: bool,
	pub scopes: String,
	pub account_creation: AccountCreation,
	pub matching: AccountMatching,
}

/// What the provider's discovery document says, so an administrator can tell the issuer is right before saving it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OidcCheck {
	pub issuer: String,
	pub authorization_endpoint: String,
	pub token_endpoint: Option<String>,
	pub userinfo_endpoint: Option<String>,
	pub scopes_supported: Vec<String>,
}

fn invalid(message: &str) -> CommonError {
	CommonError::Invalid(message.to_owned())
}

impl OidcConfig {
	pub fn normalized(mut self) -> Result<Self> {
		self.name = self.name.trim().to_owned();
		if self.name.is_empty() {
			self.name = DEFAULT_NAME.into();
		}
		if self.name.chars().count() > NAME_MAX_CHARS {
			return Err(invalid(&format!("the button name can be at most {NAME_MAX_CHARS} characters")));
		}
		self.issuer = self.issuer.trim().to_owned();
		self.client_id = self.client_id.trim().to_owned();
		self.client_secret = self.client_secret.map(|secret| secret.trim().to_owned()).filter(|secret| !secret.is_empty());
		self.scopes = if self.scopes.trim().is_empty() {
			DEFAULT_SCOPES.into()
		} else {
			self.scope_list().collect::<Vec<_>>().join(" ")
		};
		if self.client_id.is_empty() {
			return Err(invalid("enter the client ID the provider gave the panel"));
		}
		if [&self.issuer, &self.client_id, &self.scopes].iter().any(|field| field.len() > FIELD_MAX_BYTES)
			|| self.client_secret.as_ref().is_some_and(|secret| secret.len() > FIELD_MAX_BYTES)
		{
			return Err(invalid("a single sign-on field is too long"));
		}
		let issuer = Url::parse(&self.issuer).map_err(|_| invalid("the issuer must be an absolute http(s) URL"))?;
		if !matches!(issuer.scheme(), "http" | "https") || issuer.host_str().is_none() {
			return Err(invalid("the issuer must be an absolute http(s) URL"));
		}
		if issuer.query().is_some() || issuer.fragment().is_some() {
			return Err(invalid("the issuer can't have a query or a fragment"));
		}
		Ok(self)
	}

	/// Keeps the stored client secret when the update leaves it empty.
	pub fn keep_secret_from(mut self, stored: Option<&OidcConfig>) -> Self {
		if self.client_secret.as_deref().is_none_or(|secret| secret.trim().is_empty()) {
			self.client_secret = stored.and_then(|stored| stored.client_secret.clone());
		}
		self
	}

	pub fn scope_list(&self) -> impl Iterator<Item = &str> {
		self.scopes
			.split(|c: char| c.is_whitespace() || c == ',')
			.filter(|scope| !scope.is_empty() && *scope != "openid")
	}

	pub fn view(&self) -> OidcView {
		OidcView {
			enabled: self.enabled,
			name: self.name.clone(),
			issuer: self.issuer.clone(),
			client_id: self.client_id.clone(),
			client_secret_set: self.client_secret.is_some(),
			scopes: self.scopes.clone(),
			account_creation: self.account_creation,
			matching: self.matching,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sample() -> OidcConfig {
		OidcConfig {
			enabled: true,
			name: String::new(),
			issuer: " https://id.example.com/realms/panel ".into(),
			client_id: " obsidian ".into(),
			client_secret: Some(" s3cret ".into()),
			scopes: String::new(),
			account_creation: AccountCreation::default(),
			matching: AccountMatching::default(),
		}
	}

	#[test]
	fn normalizes_and_fills_defaults() {
		let config = sample().normalized().expect("valid");
		assert_eq!(config.name, DEFAULT_NAME);
		assert_eq!(config.issuer, "https://id.example.com/realms/panel");
		assert_eq!(config.client_id, "obsidian");
		assert_eq!(config.client_secret.as_deref(), Some("s3cret"));
		assert_eq!(config.scopes, DEFAULT_SCOPES);
		assert_eq!(config.account_creation, AccountCreation::ExistingOnly);
		assert_eq!(config.matching, AccountMatching::Email);
	}

	#[test]
	fn scopes_drop_openid_and_separators() {
		let config = OidcConfig { scopes: "openid, email  groups,profile".into(), ..sample() }.normalized().unwrap();
		assert_eq!(config.scopes, "email groups profile");
		let config = OidcConfig { scopes: "openid".into(), ..sample() }.normalized().unwrap();
		assert_eq!(config.scopes, "");
	}

	#[test]
	fn rejects_unusable_issuers() {
		for issuer in ["", "id.example.com", "ftp://id.example.com", "https://id.example.com/?realm=a", "https://id.example.com/#x"] {
			assert!(OidcConfig { issuer: issuer.into(), ..sample() }.normalized().is_err(), "{issuer}");
		}
		assert!(OidcConfig { client_id: "  ".into(), ..sample() }.normalized().is_err());
	}

	#[test]
	fn keeps_the_stored_secret_only_when_left_empty() {
		let stored = sample().normalized().unwrap();
		let kept = OidcConfig { client_secret: Some(String::new()), ..sample() }.keep_secret_from(Some(&stored));
		assert_eq!(kept.client_secret.as_deref(), Some("s3cret"));
		let replaced = OidcConfig { client_secret: Some("new".into()), ..sample() }.keep_secret_from(Some(&stored));
		assert_eq!(replaced.client_secret.as_deref(), Some("new"));
	}

	#[test]
	fn debug_hides_the_secret() {
		assert!(!format!("{:?}", sample()).contains("s3cret"));
	}

	#[test]
	fn reads_env_style_values() {
		let config: OidcConfig = serde_json::from_value(serde_json::json!({
			"issuer": "https://id.example.com",
			"client_id": "panel",
			"account_creation": "automatic",
			"matching": "external_id",
		}))
		.unwrap();
		assert!(config.enabled);
		assert_eq!(config.account_creation, AccountCreation::Automatic);
		assert_eq!(config.matching, AccountMatching::ExternalId);
	}
}
