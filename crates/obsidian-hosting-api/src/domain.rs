use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::slug::{AccountSlug, MAX_ACCOUNT_SLUG_LEN, MAX_SLUG_LEN, ServerSlug, SlugError, check_label};

const MAX_HOST_LEN: usize = 253;

/// Leaves room for the longest server and account labels, so every `{server}.{account}.{domain}` is a valid host name.
pub const MAX_DOMAIN_LEN: usize = MAX_HOST_LEN - (MAX_SLUG_LEN + 1) - (MAX_ACCOUNT_SLUG_LEN + 1);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
	#[error("the domain is empty")]
	Empty,
	#[error("the domain is longer than {MAX_DOMAIN_LEN} characters")]
	TooLong,
	#[error("the domain needs at least two labels, such as example.com")]
	SingleLabel,
	#[error("the top-level label may not be numeric")]
	NumericTld,
	#[error("label \"{label}\": {source}")]
	Label { label: String, source: SlugError },
}

/// The hosting domain. Parsing lower-cases it and drops a trailing dot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, example = "example.com")]
pub struct Domain(String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HostTarget {
	Panel { account: AccountSlug },
	Server { account: AccountSlug, server: ServerSlug },
}

impl Domain {
	pub fn parse(value: &str) -> Result<Self, DomainError> {
		let trimmed = value.trim();
		let normalized = trimmed.strip_suffix('.').unwrap_or(trimmed).to_ascii_lowercase();
		if normalized.is_empty() {
			return Err(DomainError::Empty);
		}
		if normalized.len() > MAX_DOMAIN_LEN {
			return Err(DomainError::TooLong);
		}
		let mut labels = 0;
		let mut last = "";
		for label in normalized.split('.') {
			check_label(label, MAX_SLUG_LEN).map_err(|source| DomainError::Label { label: label.to_owned(), source })?;
			labels += 1;
			last = label;
		}
		if labels < 2 {
			return Err(DomainError::SingleLabel);
		}
		if last.bytes().all(|b| b.is_ascii_digit()) {
			return Err(DomainError::NumericTld);
		}
		Ok(Self(normalized))
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}

	pub fn panel_host(&self, account: &AccountSlug) -> String {
		format!("{account}.{}", self.0)
	}

	pub fn server_host(&self, server: &ServerSlug, account: &AccountSlug) -> String {
		format!("{server}.{account}.{}", self.0)
	}

	/// The two records each account owns: its panel host and the wildcard its servers resolve through.
	pub fn account_record_names(&self, account: &AccountSlug) -> [String; 2] {
		[self.panel_host(account), format!("*.{account}.{}", self.0)]
	}

	/// The names on the host's certificate. `*.{domain}` covers every panel host, never a server host.
	pub fn certificate_names(&self) -> [String; 2] {
		[self.0.clone(), format!("*.{}", self.0)]
	}

	pub fn acme_challenge_name(&self) -> String {
		format!("_acme-challenge.{}", self.0)
	}

	/// Maps an incoming host name to the account panel or server it addresses. Expects the bare
	/// host: callers strip any `:port` and, on the Minecraft router, Forge's `\0FML` markers first.
	pub fn resolve(&self, host: &str) -> Option<HostTarget> {
		let host = host.strip_suffix('.').unwrap_or(host);
		if host.len() > MAX_HOST_LEN {
			return None;
		}
		let host = host.to_ascii_lowercase();
		let labels = host.strip_suffix(self.0.as_str())?.strip_suffix('.')?;
		match labels.split_once('.') {
			None => Some(HostTarget::Panel { account: AccountSlug::parse(labels).ok()? }),
			Some((server, account)) => Some(HostTarget::Server {
				account: AccountSlug::parse(account).ok()?,
				server: ServerSlug::parse(server).ok()?,
			}),
		}
	}
}

impl TryFrom<String> for Domain {
	type Error = DomainError;

	fn try_from(value: String) -> Result<Self, DomainError> {
		Self::parse(&value)
	}
}

impl From<Domain> for String {
	fn from(domain: Domain) -> String {
		domain.0
	}
}

impl FromStr for Domain {
	type Err = DomainError;

	fn from_str(value: &str) -> Result<Self, DomainError> {
		Self::parse(value)
	}
}

impl fmt::Display for Domain {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.0)
	}
}

#[cfg(test)]
#[path = "domain_tests.rs"]
mod tests;
