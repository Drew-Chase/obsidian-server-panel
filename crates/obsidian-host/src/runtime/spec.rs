use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use obsidian_hosting_api::{AccountLimits, AccountSlug, AdminSpec, CONTAINER_PANEL_PORT, Domain, PortPurpose, PublishedPort, env, format_port_list};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The panel's SFTP port inside the container, pinned through `OBSIDIAN_SFTP_PORT`.
pub const CONTAINER_SFTP_PORT: u16 = 2022;
const PANEL_PORT_VAR: &str = "OBSIDIAN_PORT";
const SFTP_PORT_VAR: &str = "OBSIDIAN_SFTP_PORT";
const STOP_GRACE_VAR: &str = "OBSIDIAN_STOP_GRACE_SECS";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PortMapping {
	pub host: u16,
	pub container: u16,
	pub tcp: bool,
	pub udp: bool,
}

/// Everything an account container is created from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContainerSpec {
	pub name: String,
	pub image: String,
	pub volume: String,
	pub network: String,
	pub ip: Ipv4Addr,
	pub memory_bytes: i64,
	pub nano_cpus: i64,
	pub pids_limit: i64,
	pub stop_timeout_secs: u32,
	pub publish_ip: String,
	pub ports: Vec<PortMapping>,
	pub env: BTreeMap<String, String>,
	/// The panel token and the admin bootstrap. Left out of the fingerprint, because a new token alone
	/// is no reason to recreate a container.
	#[serde(skip)]
	pub secret_env: BTreeMap<String, String>,
	pub labels: BTreeMap<String, String>,
}

impl ContainerSpec {
	/// A digest of everything but the secrets. A running container whose label differs is out of date.
	pub fn fingerprint(&self) -> String {
		let json = serde_json::to_vec(self).expect("a container spec serialises");
		hex::encode(Sha256::digest(json))
	}

	/// `KEY=value` pairs, secrets included.
	pub fn env_list(&self) -> Vec<String> {
		let mut merged = self.env.clone();
		merged.extend(self.secret_env.clone());
		merged.into_iter().map(|(key, value)| format!("{key}={value}")).collect()
	}

	/// Each account port maps to the same number inside, and SFTP maps to the panel's SFTP port.
	pub fn port_mappings(ports: &[PublishedPort]) -> Vec<PortMapping> {
		ports
			.iter()
			.map(|port| match port.purpose {
				PortPurpose::Sftp => PortMapping { host: port.port, container: CONTAINER_SFTP_PORT, tcp: true, udp: false },
				_ => PortMapping { host: port.port, container: port.port, tcp: port.protocol.tcp(), udp: port.protocol.udp() },
			})
			.collect()
	}
}

pub fn volume_name(account_id: i64) -> String {
	format!("obsidian-acct-{account_id}")
}

pub struct EnvInputs<'a> {
	pub domain: &'a Domain,
	pub account: &'a AccountSlug,
	pub agent_url: &'a str,
	pub token: &'a str,
	pub ports: &'a [PublishedPort],
	pub limits: &'a AccountLimits,
	pub public_url: &'a str,
	pub gateway: Ipv4Addr,
	pub admin: Option<&'a AdminSpec>,
	pub stop_grace_secs: u32,
	pub extra: &'a BTreeMap<String, String>,
}

/// The variables a hosted panel reads, split into the plain ones and the secrets.
pub fn account_env(inputs: &EnvInputs<'_>) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
	let mut plain: BTreeMap<String, String> = inputs.extra.clone();
	let sftp = inputs.ports.iter().find(|port| port.purpose == PortPurpose::Sftp).map(|port| port.port);
	let pairs = [
		(env::HOSTED_DOMAIN, inputs.domain.to_string()),
		(env::HOSTED_ACCOUNT, inputs.account.to_string()),
		(env::HOST_AGENT_URL, inputs.agent_url.to_owned()),
		(env::PUBLISHED_PORTS, format_port_list(inputs.ports)),
		(env::MEMORY_LIMIT_MB, inputs.limits.memory_mb.to_string()),
		(env::DISK_QUOTA_GB, inputs.limits.disk_gb.to_string()),
		(env::PUBLIC_URL, inputs.public_url.to_owned()),
		(env::TRUSTED_PROXIES, format!("{}/32", inputs.gateway)),
		(PANEL_PORT_VAR, CONTAINER_PANEL_PORT.to_string()),
		(SFTP_PORT_VAR, CONTAINER_SFTP_PORT.to_string()),
		(STOP_GRACE_VAR, inputs.stop_grace_secs.to_string()),
	];
	for (key, value) in pairs {
		plain.insert(key.to_owned(), value);
	}
	if let Some(port) = sftp {
		plain.insert(env::SFTP_PUBLIC_PORT.to_owned(), port.to_string());
	}
	for key in [env::HOST_AGENT_TOKEN, env::ADMIN_USERNAME, env::ADMIN_EMAIL, env::ADMIN_PASSWORD] {
		plain.remove(key);
	}
	let mut secret = BTreeMap::from([(env::HOST_AGENT_TOKEN.to_owned(), inputs.token.to_owned())]);
	if let Some(admin) = inputs.admin {
		secret.insert(env::ADMIN_USERNAME.to_owned(), admin.username.clone());
		secret.insert(env::ADMIN_EMAIL.to_owned(), admin.email.clone());
		secret.insert(env::ADMIN_PASSWORD.to_owned(), admin.password.clone());
	}
	(plain, secret)
}

#[cfg(test)]
#[path = "spec_tests.rs"]
mod tests;
