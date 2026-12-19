use obsidian_hosting_api::RouteState;
use obsidian_instances::{Instance, InstanceStatus, PowerAction, Suspension};
use obsidian_net::UpnpStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct InstanceView {
	#[serde(flatten)]
	pub instance: Instance,
	pub status: InstanceStatus,
	pub permissions: Vec<&'static str>,
	/// Set while the server, or its owner's account, is suspended. It can't start until the suspension is lifted.
	pub suspension: Option<Suspension>,
	/// What players type to join: `{slug}.{account}.{domain}` on a hosted panel, else the panel's host name with the port
	/// unless it is 25565. `null` for a server linked behind a proxy, which players join through the proxy.
	pub join_address: Option<String>,
	/// How the host agent routes the address, on a hosted panel once the agent has answered. `null` for Bedrock,
	/// which players reach on a published port instead.
	pub route: Option<RouteState>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PowerRequest {
	pub action: PowerAction,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CommandRequest {
	pub line: String,
}

#[derive(Debug, Deserialize)]
pub struct ConsoleQuery {
	pub lines: Option<usize>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PlayerNameRequest {
	pub name: String,
	/// Shown to the banned player. Only used by `ban`.
	#[serde(default)]
	pub reason: Option<String>,
	/// Makes a `ban` temporary. Omitted for a permanent ban.
	#[serde(default)]
	pub duration_secs: Option<u64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IpBanRequest {
	pub ip: String,
	#[serde(default)]
	pub reason: Option<String>,
	#[serde(default)]
	pub duration_secs: Option<u64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IpPardonRequest {
	pub ip: String,
}

#[derive(Debug, Deserialize)]
pub struct PlayerLookupQuery {
	pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MapUpnpInfo {
	pub port: u16,
	#[serde(flatten)]
	pub status: UpnpStatus,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UpnpInfo {
	pub enabled: bool,
	#[serde(flatten)]
	pub status: UpnpStatus,
	pub map_enabled: bool,
	pub maps: Vec<MapUpnpInfo>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LaunchPreviewRequest {
	pub jvm_args: String,
	pub minecraft_args: String,
	pub memory_min_mb: u32,
	pub memory_max_mb: u32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LaunchPreview {
	pub command: String,
}
