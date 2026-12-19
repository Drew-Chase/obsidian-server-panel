use color_eyre::eyre::bail;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::config::Config;

pub const DEFAULT_HTTPS_PORT: u16 = 443;
const MAX_DOMAIN_LEN: usize = 253;
const MAX_LABEL_LEN: usize = 63;

/// `OBSIDIAN_ACME_DOMAIN`, `OBSIDIAN_ACME_EMAIL` and `OBSIDIAN_ACME_STAGING`, or an `[acme]` table in `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AcmeSettings {
	/// The names the certificate covers, comma-separated in the environment. The first is the panel's address.
	#[serde(deserialize_with = "deserialize_domains")]
	pub domain: Vec<String>,
	/// Contact address for the certificate authority. Optional, because Let's Encrypt no longer sends expiry mail.
	pub email: Option<String>,
	/// Uses Let's Encrypt's staging directory, whose certificates browsers do not trust, to test without rate limits.
	pub staging: bool,
}

impl AcmeSettings {
	pub fn primary(&self) -> &str {
		&self.domain[0]
	}

	pub fn origin(&self, port: u16) -> String {
		match port {
			DEFAULT_HTTPS_PORT => format!("https://{}", self.primary()),
			port => format!("https://{}:{port}", self.primary()),
		}
	}

	pub fn contact(&self) -> Option<String> {
		self.email.as_ref().map(|email| format!("mailto:{email}"))
	}
}

fn deserialize_domains<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
	#[derive(Deserialize)]
	#[serde(untagged)]
	enum Domains {
		List(Vec<String>),
		Csv(String),
	}
	let entries = match Domains::deserialize(deserializer)? {
		Domains::List(entries) => entries,
		Domains::Csv(csv) => csv.split(',').map(str::to_owned).collect(),
	};
	let mut domains: Vec<String> = Vec::with_capacity(entries.len());
	for entry in entries.iter().map(|entry| entry.trim()).filter(|entry| !entry.is_empty()) {
		let domain = normalize_domain(entry).map_err(D::Error::custom)?;
		if !domains.contains(&domain) {
			domains.push(domain);
		}
	}
	Ok(domains)
}

/// TLS-ALPN-01 proves control of one exact name, so wildcards and IP addresses are refused.
pub fn normalize_domain(value: &str) -> Result<String, String> {
	let domain = value.trim().trim_end_matches('.').to_ascii_lowercase();
	let invalid = |reason: &str| Err(format!("ACME domain {value} {reason}"));
	if domain.is_empty() || domain.len() > MAX_DOMAIN_LEN {
		return invalid("must be between 1 and 253 characters");
	}
	if domain.starts_with("*.") {
		return invalid("is a wildcard, which needs a DNS challenge the panel does not do");
	}
	let labels: Vec<&str> = domain.split('.').collect();
	if labels.len() < 2 {
		return invalid("needs at least two labels, such as panel.example.com");
	}
	let label_ok = |label: &str| {
		(1..=MAX_LABEL_LEN).contains(&label.len())
			&& label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
			&& !label.starts_with('-')
			&& !label.ends_with('-')
	};
	if !labels.iter().all(|label| label_ok(label)) {
		return invalid("may only use letters, digits and inner hyphens, at most 63 per label (use punycode for other scripts)");
	}
	if labels.last().is_some_and(|tld| tld.bytes().all(|byte| byte.is_ascii_digit())) {
		return invalid("is an IP address; certificates are issued for domain names only");
	}
	Ok(domain)
}

fn validate_email(email: &str) -> color_eyre::Result<String> {
	let email = email.trim();
	let valid = email
		.split_once('@')
		.is_some_and(|(local, host)| !local.is_empty() && host.contains('.') && !email.contains(char::is_whitespace));
	if !valid {
		bail!("OBSIDIAN_ACME_EMAIL {email} is not an email address");
	}
	Ok(email.to_owned())
}

/// The host terminates TLS for hosted panels, so they never run their own.
pub fn is_hosted(config: &Config) -> bool {
	config.hosted_domain.as_deref().is_some_and(|domain| !domain.trim().is_empty())
}

/// Turns built-in HTTPS on only when a domain is set and the panel is self-hosted, defaults the port, and points the
/// public URL at the certificate's domain so cookies, origin checks and passkeys follow it.
pub fn resolve(config: &mut Config) -> color_eyre::Result<()> {
	let acme = config.acme.take().filter(|acme| !acme.domain.is_empty());
	let Some(mut acme) = acme else {
		if config.https_port.take().is_some() {
			tracing::warn!("OBSIDIAN_HTTPS_PORT is ignored because OBSIDIAN_ACME_DOMAIN is not set");
		}
		return Ok(());
	};
	if is_hosted(config) {
		tracing::info!("built-in HTTPS is off on hosted panels, because the host terminates TLS");
		config.https_port = None;
		return Ok(());
	}
	acme.email = acme.email.as_deref().map(validate_email).transpose()?;
	let port = config.https_port.unwrap_or(DEFAULT_HTTPS_PORT);
	if port == 0 {
		bail!("OBSIDIAN_HTTPS_PORT must not be 0");
	}
	if port == config.port {
		bail!("OBSIDIAN_HTTPS_PORT and OBSIDIAN_PORT are both {port}; the plain port redirects to HTTPS, so they must differ");
	}
	if port == config.sftp_port {
		bail!("OBSIDIAN_HTTPS_PORT and OBSIDIAN_SFTP_PORT are both {port}");
	}
	let origin = acme.origin(port);
	match config.public_url.as_deref().map(|url| url.trim().trim_end_matches('/')) {
		None => config.public_url = Some(origin),
		Some(url) if url.eq_ignore_ascii_case(&origin) => {}
		Some(url) => tracing::warn!("OBSIDIAN_PUBLIC_URL {url} differs from the HTTPS address {origin}, so links and passkeys use {url}"),
	}
	config.https_port = Some(port);
	config.acme = Some(acme);
	Ok(())
}

#[cfg(test)]
#[allow(clippy::result_large_err)]
mod tests {
	use super::*;

	fn load(jail: &mut figment::Jail) -> Result<Config, figment::Error> {
		jail.set_env("OBSIDIAN_DATA_DIR", jail.directory().display().to_string());
		Config::load().map_err(|error| error.to_string().into())
	}

	#[test]
	fn normalizes_and_refuses_domains() {
		assert_eq!(normalize_domain(" Panel.Example.COM. "), Ok("panel.example.com".to_owned()));
		assert_eq!(normalize_domain("xn--bcher-kva.example"), Ok("xn--bcher-kva.example".to_owned()));
		for bad in ["", "localhost", "*.example.com", "192.168.1.10", "-a.example.com", "a_b.example.com", "a..example.com", "bücher.example"] {
			assert!(normalize_domain(bad).is_err(), "{bad} should be refused");
		}
		assert!(normalize_domain(&format!("{}.example.com", "a".repeat(64))).is_err());
	}

	#[test]
	fn https_stays_off_without_a_domain() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_ACME_EMAIL", "admin@example.com");
			jail.set_env("OBSIDIAN_HTTPS_PORT", "8443");
			let config = load(jail)?;
			assert_eq!(config.acme, None);
			assert_eq!(config.https_port, None);
			assert_eq!(config.public_url, None);
			Ok(())
		});
	}

	#[test]
	fn domains_email_and_staging_come_from_the_environment() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_ACME_DOMAIN", "Panel.Example.com, www.example.com,panel.example.com");
			jail.set_env("OBSIDIAN_ACME_EMAIL", "admin@example.com");
			jail.set_env("OBSIDIAN_ACME_STAGING", "true");
			let config = load(jail)?;
			let acme = config.acme.expect("acme is on");
			assert_eq!(acme.domain, ["panel.example.com", "www.example.com"]);
			assert_eq!(acme.contact().as_deref(), Some("mailto:admin@example.com"));
			assert!(acme.staging);
			assert_eq!(config.https_port, Some(DEFAULT_HTTPS_PORT));
			assert_eq!(config.public_url.as_deref(), Some("https://panel.example.com"));
			Ok(())
		});
	}

	#[test]
	fn custom_port_and_config_file_table() {
		figment::Jail::expect_with(|jail| {
			jail.create_file("config.toml", "[acme]\ndomain = [\"panel.example.com\"]\n")?;
			jail.set_env("OBSIDIAN_HTTPS_PORT", "8443");
			let config = load(jail)?;
			let acme = config.acme.expect("acme is on");
			assert_eq!(acme.email, None);
			assert!(!acme.staging);
			assert_eq!(config.https_port, Some(8443));
			assert_eq!(config.public_url.as_deref(), Some("https://panel.example.com:8443"));
			Ok(())
		});
	}

	#[test]
	fn an_explicit_public_url_is_kept() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_ACME_DOMAIN", "panel.example.com");
			jail.set_env("OBSIDIAN_PUBLIC_URL", "https://mc.example.com");
			let config = load(jail)?;
			assert_eq!(config.public_url.as_deref(), Some("https://mc.example.com"));
			assert!(config.acme.is_some());
			Ok(())
		});
	}

	#[test]
	fn hosted_panels_skip_built_in_https() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_ACME_DOMAIN", "panel.example.com");
			jail.set_env("OBSIDIAN_HTTPS_PORT", "8443");
			jail.set_env("OBSIDIAN_HOSTED_DOMAIN", "obsidian.example");
			jail.set_env("OBSIDIAN_HOSTED_ACCOUNT", "acme1");
			let config = load(jail)?;
			assert_eq!(config.acme, None);
			assert_eq!(config.https_port, None);
			assert_eq!(config.public_url.as_deref(), Some("https://acme1.obsidian.example"));
			Ok(())
		});
	}

	#[test]
	fn invalid_settings_stop_the_panel() {
		for (key, value) in [
			("OBSIDIAN_ACME_DOMAIN", "*.example.com"),
			("OBSIDIAN_ACME_EMAIL", "not-an-address"),
			("OBSIDIAN_HTTPS_PORT", "1421"),
			("OBSIDIAN_HTTPS_PORT", "0"),
		] {
			figment::Jail::expect_with(|jail| {
				if key != "OBSIDIAN_ACME_DOMAIN" {
					jail.set_env("OBSIDIAN_ACME_DOMAIN", "panel.example.com");
				}
				jail.set_env(key, value);
				assert!(load(jail).is_err(), "{key}={value} should be refused");
				Ok(())
			});
		}
	}
}
