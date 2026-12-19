use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use figment::Figment;
use figment::providers::{Env, Format, Serialized, Toml};
use ipnet::Ipv4Net;
use obsidian_hosting_api::Domain;
use serde::{Deserialize, Serialize};

use crate::ports::PortPool;

pub const ENV_PREFIX: &str = "OBSIDIAN_HOST_";
pub const CONFIG_VAR: &str = "OBSIDIAN_HOST_CONFIG";
const DEFAULT_CONFIG: &str = "/etc/obsidian-host/host.toml";
const MIN_SERVICE_TOKEN_LEN: usize = 32;
pub const LETS_ENCRYPT: &str = "https://acme-v02.api.letsencrypt.org/directory";
pub const LETS_ENCRYPT_STAGING: &str = "https://acme-staging-v02.api.letsencrypt.org/directory";

/// Secrets and IDs read verbatim, because figment would turn an all-digit value into a number.
type SetText = fn(&mut HostConfig, String);

/// Later entries win, so the prefixed token overrides `CF_API_TOKEN`.
const TEXT_VARS: [(&str, SetText); 4] = [
	("OBSIDIAN_HOST_SERVICE_TOKEN", |config, value| config.service_token = value),
	("CF_API_TOKEN", |config, value| config.cloudflare.api_token = Some(value)),
	("OBSIDIAN_HOST_CLOUDFLARE__API_TOKEN", |config, value| config.cloudflare.api_token = Some(value)),
	("OBSIDIAN_HOST_CLOUDFLARE__ZONE_ID", |config, value| config.cloudflare.zone_id = Some(value)),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
	/// The hosting domain. Panels live at `{account}.{domain}`.
	pub domain: Option<String>,
	pub data_dir: PathBuf,
	/// `tiers.toml`. Relative paths start at the config file's folder.
	pub tiers: PathBuf,
	/// The bearer token billing sends. Set it through `OBSIDIAN_HOST_SERVICE_TOKEN`.
	#[serde(skip_serializing)]
	pub service_token: String,
	/// The addresses DNS records point at. Detected from the default route when unset.
	pub public_ipv4: Option<Ipv4Addr>,
	pub public_ipv6: Option<Ipv6Addr>,
	/// The port players' browsers reach the HTTPS proxy on, for `OBSIDIAN_PUBLIC_URL`.
	pub public_https_port: u16,
	pub listen: ListenConfig,
	pub docker: DockerConfig,
	pub cloudflare: CloudflareConfig,
	pub tls: TlsConfig,
	pub disk: DiskConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ListenConfig {
	pub minecraft: Vec<SocketAddr>,
	pub https: Vec<SocketAddr>,
	pub http: Vec<SocketAddr>,
	/// The billing API. Keep it on localhost or a private interface.
	pub billing: SocketAddr,
	/// The panel API, bound on the hosting network's gateway address only.
	pub panel_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DockerConfig {
	pub image: String,
	pub network: String,
	/// Used when the agent creates the network. Containers get fixed addresses from it.
	pub subnet: Ipv4Net,
	/// Host ports handed to accounts, such as `30000-30999`.
	pub port_pool: PortPool,
	/// Host address published ports bind to. Empty means every address.
	pub publish_ip: String,
	pub stop_timeout_secs: u32,
	pub pids_limit: i64,
	/// Extra environment for every account container, such as `OBSIDIAN_SMTP_*` or `OBSIDIAN_DATABASE_HOST`.
	pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudflareConfig {
	/// Set it through `CF_API_TOKEN`. Without a token the agent manages no DNS.
	#[serde(skip_serializing)]
	pub api_token: Option<String>,
	pub zone_id: Option<String>,
	pub api_base: String,
	/// Records the zone may hold. 200 for free zones created since September 2024.
	pub record_limit: usize,
	pub ttl: u32,
	pub drift_interval_secs: u64,
	/// Requests allowed per five minutes. Cloudflare's own limit is 1,200.
	pub requests_per_5min: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TlsMode {
	/// `*.{domain}` and `{domain}` from ACME DNS-01 through Cloudflare.
	Acme,
	/// `fullchain.pem` and `privkey.pem` placed in `{data_dir}/tls` by hand, reloaded when they change.
	Manual,
	/// A throwaway certificate, for `just host-dev`.
	SelfSigned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TlsConfig {
	pub mode: TlsMode,
	pub acme_email: Option<String>,
	pub acme_directory: String,
	/// Creating an ACME account accepts the CA's subscriber agreement, so the operator says so here.
	pub acme_terms_agreed: bool,
	/// How long to wait after writing the TXT records before asking the CA to check them.
	pub propagation_secs: u64,
	pub renew_before_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskConfig {
	pub interval_secs: u64,
}

impl Default for HostConfig {
	fn default() -> Self {
		Self {
			domain: None,
			data_dir: PathBuf::from("/var/lib/obsidian-host"),
			tiers: PathBuf::from("tiers.toml"),
			service_token: String::new(),
			public_ipv4: None,
			public_ipv6: None,
			public_https_port: 443,
			listen: ListenConfig::default(),
			docker: DockerConfig::default(),
			cloudflare: CloudflareConfig::default(),
			tls: TlsConfig::default(),
			disk: DiskConfig::default(),
		}
	}
}

impl Default for ListenConfig {
	fn default() -> Self {
		Self {
			minecraft: dual_stack(obsidian_hosting_api::JAVA_PORT),
			https: dual_stack(obsidian_hosting_api::HTTPS_PORT),
			http: dual_stack(80),
			billing: SocketAddr::from((Ipv4Addr::LOCALHOST, 7400)),
			panel_port: 7401,
		}
	}
}

impl Default for DockerConfig {
	fn default() -> Self {
		Self {
			image: "ghcr.io/drew-chase/obsidian-server-panel:latest".to_owned(),
			network: obsidian_hosting_api::HOSTING_NETWORK.to_owned(),
			subnet: Ipv4Net::new(Ipv4Addr::new(172, 30, 0, 0), 16).expect("the default subnet is valid"),
			port_pool: PortPool { start: 30000, end: 30999 },
			publish_ip: String::new(),
			stop_timeout_secs: 120,
			pids_limit: 4096,
			env: BTreeMap::new(),
		}
	}
}

impl Default for CloudflareConfig {
	fn default() -> Self {
		Self {
			api_token: None,
			zone_id: None,
			api_base: "https://api.cloudflare.com/client/v4".to_owned(),
			record_limit: 200,
			ttl: 60,
			drift_interval_secs: 15 * 60,
			requests_per_5min: 1000,
		}
	}
}

impl Default for TlsConfig {
	fn default() -> Self {
		Self {
			mode: TlsMode::Acme,
			acme_email: None,
			acme_directory: LETS_ENCRYPT.to_owned(),
			acme_terms_agreed: false,
			propagation_secs: 30,
			renew_before_days: 30,
		}
	}
}

impl Default for DiskConfig {
	fn default() -> Self {
		Self { interval_secs: 10 * 60 }
	}
}

fn dual_stack(port: u16) -> Vec<SocketAddr> {
	vec![SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)), SocketAddr::from((Ipv6Addr::UNSPECIFIED, port))]
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
	#[error(transparent)]
	Figment(#[from] Box<figment::Error>),
	#[error("set the hosting domain (`domain` or OBSIDIAN_HOST_DOMAIN)")]
	NoDomain,
	#[error("the domain is not valid: {0}")]
	Domain(#[from] obsidian_hosting_api::DomainError),
	#[error("OBSIDIAN_HOST_SERVICE_TOKEN must be at least {MIN_SERVICE_TOKEN_LEN} characters")]
	ServiceToken,
	#[error("the port pool {0} is empty or overlaps a port the agent listens on")]
	PortPool(PortPool),
	#[error("the port pool {0} holds port {1}, which the panel uses inside every account container")]
	ReservedPort(PortPool, u16),
	#[error("the subnet {0} is too small for account containers")]
	Subnet(Ipv4Net),
	#[error("ACME needs a Cloudflare token and zone (CF_API_TOKEN, cloudflare.zone_id) to answer DNS-01 challenges")]
	AcmeWithoutDns,
	#[error("ACME needs `tls.acme_terms_agreed = true`, which accepts the CA's subscriber agreement")]
	AcmeTerms,
	#[error("a Cloudflare token needs `cloudflare.zone_id`")]
	NoZone,
}

/// The validated configuration the agent runs with.
#[derive(Debug, Clone)]
pub struct Settings {
	pub domain: Domain,
	pub config: HostConfig,
	pub tiers_path: PathBuf,
}

impl HostConfig {
	/// Defaults, then the TOML file, then `OBSIDIAN_HOST_*` (`__` separates sections, as in
	/// `OBSIDIAN_HOST_DOCKER__IMAGE`).
	pub fn load(file: Option<&Path>) -> Result<(Self, PathBuf), ConfigError> {
		let file = file.map(Path::to_path_buf).or_else(|| std::env::var_os(CONFIG_VAR).map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG));
		let mut config = Figment::from(Serialized::defaults(Self::default()))
			.merge(Toml::file(&file))
			.merge(Env::prefixed(ENV_PREFIX).filter(|key| !is_text_var(key.as_str())).split("__"))
			.extract::<Self>()
			.map_err(Box::new)?;
		for (name, set) in TEXT_VARS {
			if let Ok(value) = std::env::var(name)
				&& !value.trim().is_empty()
			{
				set(&mut config, value.trim().to_owned());
			}
		}
		Ok((config, file))
	}

	pub fn validate(self, config_file: &Path) -> Result<Settings, ConfigError> {
		let domain = Domain::parse(self.domain.as_deref().ok_or(ConfigError::NoDomain)?)?;
		if self.service_token.len() < MIN_SERVICE_TOKEN_LEN {
			return Err(ConfigError::ServiceToken);
		}
		let pool = self.docker.port_pool;
		let listening = self.listen.minecraft.iter().chain(&self.listen.https).chain(&self.listen.http).map(SocketAddr::port).chain([self.listen.billing.port(), self.listen.panel_port]);
		if pool.is_empty() || listening.into_iter().any(|port| pool.contains(port)) {
			return Err(ConfigError::PortPool(pool));
		}
		if let Some(port) = container_ports().find(|port| pool.contains(*port)) {
			return Err(ConfigError::ReservedPort(pool, port));
		}
		if self.docker.subnet.prefix_len() > 28 {
			return Err(ConfigError::Subnet(self.docker.subnet));
		}
		if self.cloudflare.api_token.is_some() && self.cloudflare.zone_id.is_none() {
			return Err(ConfigError::NoZone);
		}
		if self.tls.mode == TlsMode::Acme {
			if self.cloudflare.api_token.is_none() {
				return Err(ConfigError::AcmeWithoutDns);
			}
			if !self.tls.acme_terms_agreed {
				return Err(ConfigError::AcmeTerms);
			}
		}
		let base = config_file.parent().unwrap_or(Path::new("."));
		let tiers_path = if self.tiers.is_absolute() { self.tiers.clone() } else { base.join(&self.tiers) };
		Ok(Settings { domain, config: self, tiers_path })
	}

	pub fn drift_interval(&self) -> Duration {
		Duration::from_secs(self.cloudflare.drift_interval_secs.max(60))
	}
}

/// Published ports keep their number inside the container, so the pool must miss the ports the
/// panel holds there: its web UI, its SFTP server and the RCON range.
fn container_ports() -> impl Iterator<Item = u16> {
	[obsidian_hosting_api::CONTAINER_PANEL_PORT, crate::runtime::CONTAINER_SFTP_PORT].into_iter().chain(obsidian_rcon::RCON_PORTS)
}

fn is_text_var(key: &str) -> bool {
	let upper = format!("{ENV_PREFIX}{}", key.to_ascii_uppercase());
	TEXT_VARS.iter().any(|(name, _)| *name == upper)
}

impl Settings {
	/// The URL a panel is reached at, which it is told as `OBSIDIAN_PUBLIC_URL`.
	pub fn panel_url(&self, account: &obsidian_hosting_api::AccountSlug) -> String {
		let host = self.domain.panel_host(account);
		match self.config.public_https_port {
			443 => format!("https://{host}"),
			port => format!("https://{host}:{port}"),
		}
	}
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
