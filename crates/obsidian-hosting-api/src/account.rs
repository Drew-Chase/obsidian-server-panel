use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::domain::Domain;
use crate::slug::AccountSlug;

pub const MAX_PUBLISHED_PORTS: u16 = 64;

/// Headroom the container gets above the heap budget: the panel itself plus each JVM's
/// off-heap memory, so committing the whole budget never wakes the OOM killer.
const PANEL_OVERHEAD_MB: u32 = 512;
const OFF_HEAP_DIVISOR: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AccountLimits {
	/// The heap the account's servers may commit in total, the figure customers buy.
	pub memory_mb: u32,
	/// 1000 is one core.
	pub cpu_millicores: u32,
	pub disk_gb: u32,
	/// Host ports for traffic without a host name, such as Bedrock, voice chat and Votifier. SFTP is extra.
	pub published_ports: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LimitsError {
	#[error("memory must be above zero")]
	NoMemory,
	#[error("CPU must be above zero")]
	NoCpu,
	#[error("disk must be above zero")]
	NoDisk,
	#[error("at most {MAX_PUBLISHED_PORTS} published ports")]
	TooManyPorts,
}

impl AccountLimits {
	pub fn validate(&self) -> Result<(), LimitsError> {
		if self.memory_mb == 0 {
			return Err(LimitsError::NoMemory);
		}
		if self.cpu_millicores == 0 {
			return Err(LimitsError::NoCpu);
		}
		if self.disk_gb == 0 {
			return Err(LimitsError::NoDisk);
		}
		if self.published_ports > MAX_PUBLISHED_PORTS {
			return Err(LimitsError::TooManyPorts);
		}
		Ok(())
	}

	pub fn container_memory_mb(&self) -> u32 {
		self.memory_mb.saturating_add(self.memory_mb / OFF_HEAP_DIVISOR).saturating_add(PANEL_OVERHEAD_MB)
	}

	pub fn nano_cpus(&self) -> i64 {
		i64::from(self.cpu_millicores) * 1_000_000
	}
}

/// A plan from the agent's `tiers.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Tier {
	pub id: String,
	pub name: String,
	#[serde(flatten)]
	pub limits: AccountLimits,
}

/// Billing's request to create an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AccountSpec {
	pub slug: AccountSlug,
	pub tier: String,
	pub admin: AdminSpec,
}

/// The panel's first admin, injected as `OBSIDIAN_ADMIN_*` so setup is skipped.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AdminSpec {
	pub username: String,
	pub email: String,
	#[schema(format = Password)]
	pub password: String,
}

impl fmt::Debug for AdminSpec {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("AdminSpec")
			.field("username", &self.username)
			.field("email", &self.email)
			.field("password", &"<redacted>")
			.finish()
	}
}

/// What the panel learns about its own account from the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AccountInfo {
	pub account: AccountSlug,
	pub domain: Domain,
	pub tier: String,
	pub limits: AccountLimits,
	pub published_ports: Vec<PublishedPort>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PortProtocol {
	Tcp,
	Udp,
	Both,
}

impl PortProtocol {
	pub fn tcp(self) -> bool {
		matches!(self, Self::Tcp | Self::Both)
	}

	pub fn udp(self) -> bool {
		matches!(self, Self::Udp | Self::Both)
	}

	fn as_str(self) -> &'static str {
		match self {
			Self::Tcp => "tcp",
			Self::Udp => "udp",
			Self::Both => "both",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PortPurpose {
	Sftp,
	/// Free for the account's servers to bind.
	Extra,
	/// A purpose added by a newer agent than this panel knows.
	#[serde(other)]
	Unknown,
}

/// A host port forwarded to the same port number inside the account container, so servers
/// that advertise their own port (Geyser, voice chat) advertise the right one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct PublishedPort {
	pub port: u16,
	pub protocol: PortProtocol,
	pub purpose: PortPurpose,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortListError {
	#[error("\"{0}\" is not a port, expected 30001, 30001/tcp, 30001/udp or 30001/both")]
	Invalid(String),
	#[error("port {0} is listed twice")]
	Duplicate(u16),
}

/// Parses `OBSIDIAN_PUBLISHED_PORTS`: comma-separated `port[/tcp|udp|both]`, defaulting to both.
pub fn parse_port_list(value: &str) -> Result<Vec<PublishedPort>, PortListError> {
	let mut ports: Vec<PublishedPort> = Vec::new();
	for entry in value.split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
		let port = entry.parse::<PublishedPort>()?;
		if ports.iter().any(|existing| existing.port == port.port) {
			return Err(PortListError::Duplicate(port.port));
		}
		ports.push(port);
	}
	Ok(ports)
}

/// Formats the `Extra` ports for `OBSIDIAN_PUBLISHED_PORTS`. SFTP has its own variable.
pub fn format_port_list(ports: &[PublishedPort]) -> String {
	ports.iter().filter(|port| port.purpose == PortPurpose::Extra).map(PublishedPort::to_string).collect::<Vec<_>>().join(",")
}

impl FromStr for PublishedPort {
	type Err = PortListError;

	fn from_str(entry: &str) -> Result<Self, PortListError> {
		let invalid = || PortListError::Invalid(entry.to_owned());
		let (port, protocol) = entry.split_once('/').unwrap_or((entry, "both"));
		let port = port.trim().parse::<u16>().ok().filter(|&port| port != 0).ok_or_else(invalid)?;
		let protocol = match protocol.trim().to_ascii_lowercase().as_str() {
			"tcp" => PortProtocol::Tcp,
			"udp" => PortProtocol::Udp,
			"both" => PortProtocol::Both,
			_ => return Err(invalid()),
		};
		Ok(Self { port, protocol, purpose: PortPurpose::Extra })
	}
}

impl fmt::Display for PublishedPort {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}/{}", self.port, self.protocol.as_str())
	}
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
