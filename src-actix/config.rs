use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::OnceLock;

use figment::providers::{Env, Format, Serialized, Toml};
use figment::Figment;
use ipnet::IpNet;
use obsidian_auth::{OidcConfig, TwoFactorPolicy};
use obsidian_backups::OffsiteConfig;
use obsidian_instances::{PortRange, parse_port_ranges};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::https::settings::AcmeSettings;
use crate::hosting::HostedConfig;

const DATA_DIR_VAR: &str = "OBSIDIAN_DATA_DIR";
const DEFAULT_DATA_DIR: &str = "data";

static DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();
const ENV_PREFIX: &str = "OBSIDIAN_";
const NESTED_SECTIONS: [&str; 5] = ["smtp", "admin", "s3", "oidc", "acme"];
const DEFAULT_SMTP_PORT: u16 = 587;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	pub bind: String,
	pub port: u16,
	/// Port of the embedded SFTP server. `0` disables it.
	pub sftp_port: u16,
	pub data_dir: PathBuf,
	pub public_url: Option<String>,
	pub timezone: String,
	pub smtp: Option<SmtpConfig>,
	pub admin: AdminBootstrap,
	/// Setup code chosen in advance, for images that can't show the log. A random one is created when unset.
	pub setup_code: Option<String>,
	/// Reverse proxies whose forwarding headers are trusted when they are the TCP peer.
	#[serde(deserialize_with = "deserialize_proxies")]
	pub trusted_proxies: Vec<IpNet>,
	/// Environment override for the default UPnP toggle. `None` defers to the settings table.
	pub upnp_default: Option<bool>,
	/// Environment override for the graceful stop timeout. `None` defers to the settings table.
	pub stop_timeout_secs: Option<u64>,
	/// Seconds the host gives the panel to stop after its signal. Defaults to 90 in Docker; `0` disables the stop timeout warning.
	pub stop_grace_secs: Option<u64>,
	/// Environment override for the free space, in gigabytes, below which administrators are warned. `0` turns the warning off.
	pub disk_warn_gb: Option<u64>,
	/// Where backups are stored. Pins the folder, so it cannot be changed in the panel. Relative paths start at the data dir.
	pub backups_dir: Option<PathBuf>,
	/// Environment override for how many days activity entries are kept. `None` defers to the settings table.
	pub activity_retention_days: Option<u32>,
	/// Environment override for how many days security events are kept. `None` defers to the settings table.
	pub security_retention_days: Option<u32>,
	/// Environment override for how many days read notifications are kept. `None` defers to the settings table.
	pub notification_retention_days: Option<u32>,
	/// Environment override for how many days schedule runs are kept. `None` defers to the settings table.
	pub schedule_run_retention_days: Option<u32>,
	/// `mysql://user:password@host:port` of a host servers get databases on, read-only in the panel.
	pub database_host: Option<String>,
	/// Environment override for how many databases a server may have. `None` defers to the settings table.
	pub database_limit: Option<u32>,
	/// Environment override for who must use two-factor (`optional`, `required`, `every_login`). `None` defers to the panel.
	pub two_factor: Option<TwoFactorPolicy>,
	/// Port ranges pinned by username, as a TOML table or the `alice=30000-30019,bob=30020-30039` string
	/// `OBSIDIAN_PORT_RANGES` provides. They win over the ranges set in the panel.
	#[serde(skip_serializing, deserialize_with = "deserialize_port_ranges")]
	pub port_ranges: Vec<(String, PortRange)>,
	/// Environment override for the Prometheus endpoint toggle. `None` defers to the settings table.
	pub metrics_enabled: Option<bool>,
	/// Environment override for the update check. `false` keeps the panel from asking GitHub for releases. `None` defers to the settings table.
	pub update_check: Option<bool>,
	/// A service token for billing and provisioning systems, at least 32 characters. It can't be revoked in the panel.
	pub service_token: Option<String>,
	/// Off-site backup storage from `OBSIDIAN_S3_*`, which pins it read-only in the panel. See `OffsiteConfig` for the fields.
	pub s3: Option<OffsiteConfig>,
	/// Single sign-on from `OBSIDIAN_OIDC_*`, which pins it read-only in the panel. See `OidcConfig` for the fields.
	pub oidc: Option<OidcConfig>,
	/// Built-in HTTPS from `OBSIDIAN_ACME_*`. Cleared on load unless it names a domain and the panel is not hosted.
	pub acme: Option<AcmeSettings>,
	/// Port the built-in HTTPS listens on. Defaults to 443 while `acme` is set and is cleared otherwise.
	pub https_port: Option<u16>,
	/// The hosting platform's domain. Set on hosted panels, whose TLS the host terminates.
	pub hosted_domain: Option<String>,
	/// Starts servers confined to their own folder with Landlock (Linux only). `OBSIDIAN_SANDBOX=off` turns it off.
	#[serde(deserialize_with = "deserialize_switch")]
	pub sandbox: bool,
	/// The port users connect to for SFTP when it differs from `sftp_port`, such as a hosted account's published port.
	pub sftp_public_port: Option<u16>,
	/// The most heap, in megabytes, that the servers running or starting with the panel may have together.
	pub memory_limit_mb: Option<u32>,
	/// Gigabytes the data folder and the backups may hold together.
	pub disk_quota_gb: Option<u32>,
	/// Hosted mode, from the variables the host agent sets. See `HostedConfig`.
	#[serde(skip)]
	pub hosted: Option<HostedConfig>,
}

impl Default for Config {
	fn default() -> Self {
		Self {
			bind: "0.0.0.0".into(),
			port: 1421,
			sftp_port: 2022,
			data_dir: default_data_dir(),
			public_url: None,
			timezone: "UTC".into(),
			smtp: None,
			admin: AdminBootstrap::default(),
			setup_code: None,
			trusted_proxies: Vec::new(),
			upnp_default: None,
			stop_timeout_secs: None,
			stop_grace_secs: None,
			disk_warn_gb: None,
			backups_dir: None,
			activity_retention_days: None,
			security_retention_days: None,
			notification_retention_days: None,
			schedule_run_retention_days: None,
			database_host: None,
			database_limit: None,
			two_factor: None,
			port_ranges: Vec::new(),
			metrics_enabled: None,
			update_check: None,
			service_token: None,
			s3: None,
			oidc: None,
			acme: None,
			https_port: None,
			hosted_domain: None,
			sandbox: true,
			sftp_public_port: None,
			memory_limit_mb: None,
			disk_quota_gb: None,
			hosted: None,
		}
	}
}

/// Accepts a TOML array or the comma-separated string `OBSIDIAN_TRUSTED_PROXIES` provides.
/// Each entry is a CIDR or a bare address, which becomes a single-host network.
fn deserialize_proxies<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<IpNet>, D::Error> {
	#[derive(Deserialize)]
	#[serde(untagged)]
	enum Entries {
		List(Vec<String>),
		Csv(String),
	}
	let entries: Vec<String> = match Entries::deserialize(deserializer)? {
		Entries::List(entries) => entries,
		Entries::Csv(csv) => csv.split(',').map(str::to_owned).collect(),
	};
	entries
		.iter()
		.map(|entry| entry.trim())
		.filter(|entry| !entry.is_empty())
		.map(|entry| {
			entry
				.parse::<IpNet>()
				.or_else(|_| entry.parse::<IpAddr>().map(IpNet::from))
				.map_err(D::Error::custom)
		})
		.collect()
}

fn deserialize_port_ranges<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<(String, PortRange)>, D::Error> {
	#[derive(Deserialize)]
	#[serde(untagged)]
	enum Ranges {
		Table(std::collections::BTreeMap<String, String>),
		Csv(String),
	}
	match Ranges::deserialize(deserializer)? {
		Ranges::Table(table) => table
			.into_iter()
			.map(|(username, range)| range.parse().map(|range| (username, range)).map_err(D::Error::custom))
			.collect(),
		Ranges::Csv(csv) => parse_port_ranges(&csv).map_err(D::Error::custom),
	}
}

/// Accepts a TOML boolean or the `on`/`off` words an environment variable carries.
fn deserialize_switch<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
	#[derive(Deserialize)]
	#[serde(untagged)]
	enum Switch {
		Bool(bool),
		Number(i64),
		Word(String),
	}
	match Switch::deserialize(deserializer)? {
		Switch::Bool(on) => Ok(on),
		Switch::Number(number) => Ok(number != 0),
		Switch::Word(word) => match word.trim().to_ascii_lowercase().as_str() {
			"on" | "true" | "yes" => Ok(true),
			"off" | "false" | "no" => Ok(false),
			_ => Err(D::Error::custom(format!("expected on or off, not {word:?}"))),
		},
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmtpConfig {
	pub host: String,
	#[serde(default = "default_smtp_port")]
	pub port: u16,
	pub username: Option<String>,
	pub password: Option<String>,
	pub from: String,
	#[serde(default)]
	pub tls: SmtpTls,
}

fn default_smtp_port() -> u16 {
	DEFAULT_SMTP_PORT
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtpTls {
	None,
	#[default]
	Starttls,
	Tls,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdminBootstrap {
	pub username: Option<String>,
	pub email: Option<String>,
	pub password: Option<String>,
}

impl Config {
	pub fn data_dir() -> PathBuf {
		if let Some(dir) = DATA_DIR_OVERRIDE.get() {
			return dir.clone();
		}
		std::env::var_os(DATA_DIR_VAR).map_or_else(default_data_dir, PathBuf::from)
	}

	#[cfg(feature = "service")]
	pub fn override_data_dir(dir: PathBuf) {
		let _ = DATA_DIR_OVERRIDE.set(dir);
	}

	pub fn load() -> color_eyre::Result<Self> {
		let data_dir = Self::data_dir();
		let mut config = Figment::from(Serialized::defaults(Self::default()))
			.merge(Toml::file(data_dir.join("config.toml")))
			.merge(env_provider())
			.extract::<Self>()?;
		config.s3 = text_from_env("S3", &S3_TEXT, config.s3.take());
		config.oidc = text_from_env("OIDC", &OIDC_TEXT, config.oidc.take());
		crate::https::settings::resolve(&mut config)?;
		config.hosted = HostedConfig::from_env()?;
		if let Some(hosted) = config.hosted.as_ref().filter(|_| config.public_url.is_none()) {
			config.public_url = Some(format!("https://{}", hosted.domain.panel_host(&hosted.account)));
		}
		Ok(Self { data_dir, ..config })
	}
}

#[cfg(all(feature = "tray", not(debug_assertions)))]
fn default_data_dir() -> PathBuf {
	dirs::data_dir().map_or_else(|| PathBuf::from(DEFAULT_DATA_DIR), |dir| dir.join("Obsidian"))
}

#[cfg(not(all(feature = "tray", not(debug_assertions))))]
fn default_data_dir() -> PathBuf {
	PathBuf::from(DEFAULT_DATA_DIR)
}

type TextField<T> = (&'static str, fn(&mut T, String));

// Figment reads an all-digit key, secret or passphrase as a number, so these are taken exactly as written instead.
const S3_TEXT: [TextField<OffsiteConfig>; 7] = [
	("ENDPOINT", |s3, value| s3.endpoint = Some(value)),
	("REGION", |s3, value| s3.region = value),
	("BUCKET", |s3, value| s3.bucket = value),
	("PREFIX", |s3, value| s3.prefix = value),
	("ACCESS_KEY_ID", |s3, value| s3.access_key_id = value),
	("SECRET_ACCESS_KEY", |s3, value| s3.secret_access_key = value),
	("PASSPHRASE", |s3, value| s3.passphrase = value),
];

const OIDC_TEXT: [TextField<OidcConfig>; 5] = [
	("NAME", |oidc, value| oidc.name = value),
	("ISSUER", |oidc, value| oidc.issuer = value),
	("CLIENT_ID", |oidc, value| oidc.client_id = value),
	("CLIENT_SECRET", |oidc, value| oidc.client_secret = Some(value)),
	("SCOPES", |oidc, value| oidc.scopes = value),
];

fn is_text<T>(key: &str, section: &str, fields: &[TextField<T>]) -> bool {
	key.to_ascii_uppercase()
		.strip_prefix(section)
		.and_then(|rest| rest.strip_prefix('_'))
		.is_some_and(|field| fields.iter().any(|(name, _)| *name == field))
}

fn text_from_env<T: Default>(section: &str, fields: &[TextField<T>], mut current: Option<T>) -> Option<T> {
	for (name, set) in fields {
		if let Ok(value) = std::env::var(format!("{ENV_PREFIX}{section}_{name}")) {
			set(current.get_or_insert_with(T::default), value);
		}
	}
	current
}

fn env_provider() -> Env {
	Env::prefixed(ENV_PREFIX)
		.filter(|key| !is_text(key.as_str(), "S3", &S3_TEXT) && !is_text(key.as_str(), "OIDC", &OIDC_TEXT))
		.map(|key| {
			let key = key.as_str().to_ascii_lowercase();
			let nested = NESTED_SECTIONS.iter().find_map(|section| {
				key.strip_prefix(section)
					.and_then(|rest| rest.strip_prefix('_'))
					.map(|rest| format!("{section}.{rest}"))
			});
			nested.unwrap_or(key).into()
		})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	#[allow(clippy::result_large_err)]
	fn env_overrides_nested_sections() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_DATA_DIR", jail.directory().display().to_string());
			jail.create_file("config.toml", "port = 2000\ntimezone = \"Europe/Berlin\"")?;
			jail.set_env("OBSIDIAN_PORT", "3000");
			jail.set_env("OBSIDIAN_SMTP_HOST", "mail.example.com");
			jail.set_env("OBSIDIAN_SMTP_FROM", "panel@example.com");
			jail.set_env("OBSIDIAN_ADMIN_USERNAME", "root");
			jail.set_env("OBSIDIAN_TRUSTED_PROXIES", "127.0.0.1, 10.0.0.0/8,::1");
			jail.set_env("OBSIDIAN_UPNP_DEFAULT", "true");
			jail.set_env("OBSIDIAN_STOP_TIMEOUT_SECS", "90");
			jail.set_env("OBSIDIAN_STOP_GRACE_SECS", "120");
			jail.set_env("OBSIDIAN_BACKUPS_DIR", "/srv/backups");
			jail.set_env("OBSIDIAN_ACTIVITY_RETENTION_DAYS", "30");
			jail.set_env("OBSIDIAN_SECURITY_RETENTION_DAYS", "200");
			jail.set_env("OBSIDIAN_NOTIFICATION_RETENTION_DAYS", "14");
			jail.set_env("OBSIDIAN_SCHEDULE_RUN_RETENTION_DAYS", "45");
			jail.set_env("OBSIDIAN_DATABASE_HOST", "mysql://root:secret@127.0.0.1:3306");
			jail.set_env("OBSIDIAN_DATABASE_LIMIT", "4");
			jail.set_env("OBSIDIAN_TWO_FACTOR", "every_login");
			jail.set_env("OBSIDIAN_PORT_RANGES", "alice=30000-30019,bob=30020");
			jail.set_env("OBSIDIAN_METRICS_ENABLED", "true");
			jail.set_env("OBSIDIAN_UPDATE_CHECK", "false");
			jail.set_env("OBSIDIAN_DISK_WARN_GB", "20");
			jail.set_env("OBSIDIAN_SERVICE_TOKEN", "billing-token-from-the-environment");
			let config = Config::load().map_err(|e| e.to_string())?;
			assert_eq!(config.port, 3000);
			assert_eq!(config.timezone, "Europe/Berlin");
			let smtp = config.smtp.expect("smtp section");
			assert_eq!(smtp.host, "mail.example.com");
			assert_eq!(smtp.port, DEFAULT_SMTP_PORT);
			assert_eq!(config.admin.username.as_deref(), Some("root"));
			assert_eq!(config.trusted_proxies.len(), 3);
			assert!(config.trusted_proxies[0].contains(&IpAddr::from([127, 0, 0, 1])));
			assert!(config.trusted_proxies[1].contains(&IpAddr::from([10, 1, 2, 3])));
			assert_eq!(config.upnp_default, Some(true));
			assert_eq!(config.stop_timeout_secs, Some(90));
			assert_eq!(config.stop_grace_secs, Some(120));
			assert_eq!(config.disk_warn_gb, Some(20));
			assert_eq!(config.backups_dir, Some(PathBuf::from("/srv/backups")));
			assert_eq!(config.activity_retention_days, Some(30));
			assert_eq!(config.security_retention_days, Some(200));
			assert_eq!(config.notification_retention_days, Some(14));
			assert_eq!(config.schedule_run_retention_days, Some(45));
			assert_eq!(config.database_host.as_deref(), Some("mysql://root:secret@127.0.0.1:3306"));
			assert_eq!(config.database_limit, Some(4));
			assert_eq!(config.two_factor, Some(TwoFactorPolicy::EveryLogin));
			assert_eq!(config.port_ranges.len(), 2);
			assert_eq!(config.port_ranges[1], ("bob".to_owned(), PortRange { start: 30020, end: 30020 }));
			assert_eq!(config.metrics_enabled, Some(true));
			assert_eq!(config.update_check, Some(false));
			assert_eq!(config.service_token.as_deref(), Some("billing-token-from-the-environment"));
			Ok(())
		});
	}

	#[test]
	#[allow(clippy::result_large_err)]
	fn s3_settings_come_from_the_environment() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_DATA_DIR", jail.directory().display().to_string());
			jail.set_env("OBSIDIAN_S3_ENDPOINT", "https://account.r2.cloudflarestorage.com");
			jail.set_env("OBSIDIAN_S3_REGION", "auto");
			jail.set_env("OBSIDIAN_S3_BUCKET", "backups");
			jail.set_env("OBSIDIAN_S3_ACCESS_KEY_ID", "0123456789");
			jail.set_env("OBSIDIAN_S3_SECRET_ACCESS_KEY", "secret");
			jail.set_env("OBSIDIAN_S3_PASSPHRASE", "123456789012345");
			jail.set_env("OBSIDIAN_S3_PATH_STYLE", "true");
			jail.set_env("OBSIDIAN_S3_KEEP_DAILY", "14");
			jail.set_env("OBSIDIAN_S3_BANDWIDTH_MBPS", "50");
			let config = Config::load().map_err(|e| e.to_string())?;
			let s3 = config.s3.expect("s3 section");
			assert_eq!(s3.bucket, "backups");
			assert_eq!(s3.access_key_id, "0123456789");
			assert_eq!(s3.passphrase, "123456789012345");
			assert!(s3.path_style);
			assert_eq!((s3.keep_daily, s3.keep_weekly, s3.bandwidth_mbps), (14, 4, 50));
			assert!(s3.auto_upload);
			assert!(s3.normalized().is_ok());
			Ok(())
		});
	}

	#[test]
	#[allow(clippy::result_large_err)]
	fn hosted_mode_comes_from_the_host_agent() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_DATA_DIR", jail.directory().display().to_string());
			jail.set_env("OBSIDIAN_HOSTED_DOMAIN", "Play.Example.com");
			jail.set_env("OBSIDIAN_HOSTED_ACCOUNT", "1234");
			jail.set_env("OBSIDIAN_HOST_AGENT_URL", "http://172.30.0.1:8420");
			jail.set_env("OBSIDIAN_HOST_AGENT_TOKEN", "0000111122223333");
			jail.set_env("OBSIDIAN_PUBLISHED_PORTS", "25590/udp, 25591");
			jail.set_env("OBSIDIAN_SFTP_PUBLIC_PORT", "30022");
			jail.set_env("OBSIDIAN_MEMORY_LIMIT_MB", "6144");
			jail.set_env("OBSIDIAN_DISK_QUOTA_GB", "40");
			let config = Config::load().map_err(|e| e.to_string())?;
			let hosted = config.hosted.expect("hosted");
			assert_eq!(hosted.account.as_str(), "1234");
			assert_eq!(hosted.agent_token.as_deref(), Some("0000111122223333"));
			assert_eq!(hosted.published.len(), 2);
			assert_eq!(config.public_url.as_deref(), Some("https://1234.play.example.com"));
			assert_eq!((config.sftp_public_port, config.memory_limit_mb, config.disk_quota_gb), (Some(30022), Some(6144), Some(40)));
			assert!(hosted.hosting().agent.is_some());

			jail.set_env("OBSIDIAN_HOSTED_ACCOUNT", "");
			assert!(Config::load().is_err(), "a domain without an account must stop the panel");
			Ok(())
		});
	}

	#[test]
	#[allow(clippy::result_large_err)]
	fn oidc_settings_come_from_the_environment() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_DATA_DIR", jail.directory().display().to_string());
			jail.set_env("OBSIDIAN_OIDC_ISSUER", "https://id.example.com/realms/hosting");
			jail.set_env("OBSIDIAN_OIDC_CLIENT_ID", "1234567890");
			jail.set_env("OBSIDIAN_OIDC_CLIENT_SECRET", "000111");
			jail.set_env("OBSIDIAN_OIDC_NAME", "Billing account");
			jail.set_env("OBSIDIAN_OIDC_ACCOUNT_CREATION", "automatic");
			jail.set_env("OBSIDIAN_OIDC_MATCHING", "external_id");
			let config = Config::load().map_err(|e| e.to_string())?;
			let oidc = config.oidc.expect("oidc section").normalized().map_err(|e| e.to_string())?;
			assert!(oidc.enabled);
			assert_eq!(oidc.client_id, "1234567890");
			assert_eq!(oidc.client_secret.as_deref(), Some("000111"));
			assert_eq!(oidc.name, "Billing account");
			assert_eq!(oidc.account_creation, obsidian_auth::AccountCreation::Automatic);
			assert_eq!(oidc.matching, obsidian_auth::AccountMatching::ExternalId);
			Ok(())
		});
	}

	#[test]
	#[allow(clippy::result_large_err)]
	fn the_sandbox_is_on_unless_turned_off() {
		figment::Jail::expect_with(|jail| {
			jail.set_env("OBSIDIAN_DATA_DIR", jail.directory().display().to_string());
			assert!(Config::load().map_err(|e| e.to_string())?.sandbox);
			for (value, on) in [("off", false), ("OFF", false), ("false", false), ("0", false), ("on", true), ("true", true)] {
				jail.set_env("OBSIDIAN_SANDBOX", value);
				assert_eq!(Config::load().map_err(|e| e.to_string())?.sandbox, on, "OBSIDIAN_SANDBOX={value}");
			}
			jail.set_env("OBSIDIAN_SANDBOX", "maybe");
			assert!(Config::load().is_err(), "a typo must not turn isolation off");
			Ok(())
		});
	}
}
