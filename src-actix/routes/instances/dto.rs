use obsidian_instances::{Instance, InstanceStatus, PowerAction};
use obsidian_net::UpnpStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct InstanceView {
	#[serde(flatten)]
	pub instance: Instance,
	pub status: InstanceStatus,
	pub permissions: Vec<&'static str>,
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
