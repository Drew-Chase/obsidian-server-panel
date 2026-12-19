use std::path::PathBuf;

use chrono::{DateTime, Utc};
use obsidian_common::{InstanceId, Loader, UserId};
use obsidian_runner::{LEGACY_PROTOCOL, PROTOCOL_VERSION, RunState, RunnerInfo};
use serde::{Deserialize, Serialize};
use strum::EnumString;
use utoipa::ToSchema;

use crate::ticks::TickStats;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Instance {
	pub id: InstanceId,
	pub owner_id: UserId,
	pub name: String,
	/// The DNS label a hosted panel routes players by: `{slug}.{account}.{domain}`. Unique across the panel.
	pub slug: String,
	#[schema(value_type = String)]
	pub loader: Loader,
	pub mc_version: String,
	pub loader_version: Option<String>,
	pub java_runtime_id: Option<i64>,
	pub jvm_args: String,
	pub minecraft_args: String,
	pub memory_min_mb: u32,
	pub memory_max_mb: u32,
	pub port: u16,
	pub upnp_enabled: bool,
	pub rcon_enabled: bool,
	pub rcon_port: Option<u16>,
	pub auto_start: bool,
	pub crash_restart: bool,
	/// Whether a light listener holds the port while the server is stopped and starts it when a player joins.
	pub wake_on_join: bool,
	/// The largest maximum heap an administrator lets this server have.
	pub memory_limit_mb: Option<u32>,
	/// Gigabytes an administrator lets this server's folder and backups hold.
	pub disk_limit_gb: Option<u32>,
	pub imported: bool,
	pub script_ack_digest: Option<String>,
	#[schema(value_type = Option<String>)]
	pub icon_path: Option<PathBuf>,
	#[schema(value_type = Option<String>)]
	pub banner_path: Option<PathBuf>,
	#[schema(value_type = String)]
	pub directory: PathBuf,
	pub created_at: DateTime<Utc>,
	pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SoftwareState {
	#[schema(value_type = String)]
	pub loader: Loader,
	pub mc_version: String,
	pub loader_version: Option<String>,
	pub java_runtime_id: Option<i64>,
}

impl From<&Instance> for SoftwareState {
	fn from(instance: &Instance) -> Self {
		Self {
			loader: instance.loader,
			mc_version: instance.mc_version.clone(),
			loader_version: instance.loader_version.clone(),
			java_runtime_id: instance.java_runtime_id,
		}
	}
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateInstance {
	pub name: String,
	/// The server's address label. Made from the name when omitted.
	#[serde(default)]
	pub slug: Option<String>,
	#[schema(value_type = String)]
	pub loader: Loader,
	pub mc_version: String,
	pub loader_version: Option<String>,
	pub java_runtime_id: Option<i64>,
	#[serde(default)]
	pub java_component: Option<String>,
	pub port: Option<u16>,
	#[serde(default)]
	pub upnp_enabled: Option<bool>,
	pub accept_eula: bool,
	#[serde(skip)]
	pub imported: bool,
	#[serde(skip)]
	pub defer_install: bool,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateInstance {
	pub name: Option<String>,
	/// A new address label. The old one keeps working for 7 days.
	pub slug: Option<String>,
	pub jvm_args: Option<String>,
	pub minecraft_args: Option<String>,
	pub memory_min_mb: Option<u32>,
	pub memory_max_mb: Option<u32>,
	#[serde(default, deserialize_with = "present")]
	#[schema(value_type = Option<i64>)]
	pub java_runtime_id: Option<Option<i64>>,
	pub port: Option<u16>,
	pub upnp_enabled: Option<bool>,
	pub rcon_enabled: Option<bool>,
	pub auto_start: Option<bool>,
	pub crash_restart: Option<bool>,
	pub wake_on_join: Option<bool>,
	#[schema(value_type = Option<String>)]
	pub loader: Option<Loader>,
	pub mc_version: Option<String>,
	#[serde(default, deserialize_with = "present")]
	#[schema(value_type = Option<String>)]
	pub loader_version: Option<Option<String>>,
	#[serde(default)]
	pub override_import: bool,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
	T::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstanceStatus {
	#[schema(value_type = String)]
	pub state: RunState,
	pub pid: Option<u32>,
	pub started_at: Option<DateTime<Utc>>,
	pub installing: bool,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub crash_hints: Vec<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub runner: Option<RunnerVersion>,
	/// True while the server is stopped and a light listener on its port waits for a player to wake it.
	pub sleeping: bool,
}

impl Default for InstanceStatus {
	fn default() -> Self {
		Self { state: RunState::Stopped, pid: None, started_at: None, installing: false, crash_hints: Vec::new(), runner: None, sleeping: false }
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct RunnerVersion {
	pub protocol: u32,
	pub build: Option<String>,
	/// The server runs confined to its own folder.
	pub sandboxed: bool,
	/// This panel confines the servers it starts, but this one started unconfined, for example before an update.
	pub isolation_pending: bool,
	pub restart_suggested: bool,
}

impl RunnerVersion {
	pub fn from_runner(info: Option<RunnerInfo>, isolating: bool) -> Self {
		let (protocol, build, sandboxed) =
			info.map_or((LEGACY_PROTOCOL, None, false), |info| (info.protocol, Some(info.build), info.sandboxed));
		let isolation_pending = isolating && !sandboxed;
		Self { protocol, build, sandboxed, isolation_pending, restart_suggested: protocol < PROTOCOL_VERSION || isolation_pending }
	}
}

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct InstanceStats {
	pub cpu_percent: f32,
	pub memory_bytes: u64,
	pub players_online: Option<u32>,
	pub player_names: Option<Vec<String>>,
	pub max_players: Option<u32>,
	pub motd: Option<String>,
	pub ticks: TickStats,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Player {
	pub name: String,
	pub uuid: Option<String>,
	pub online: bool,
	pub op: bool,
	pub whitelisted: bool,
	pub banned: bool,
	pub ban: Option<BanDetails>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct BanDetails {
	pub reason: Option<String>,
	pub source: Option<String>,
	/// Unix seconds.
	pub created: Option<i64>,
	/// Unix seconds; `None` for a permanent ban.
	pub expires: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct IpBan {
	pub ip: String,
	#[serde(flatten)]
	pub details: BanDetails,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UuidSource {
	Usercache,
	Mojang,
	Offline,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlayerLookup {
	pub name: String,
	pub uuid: String,
	pub source: UuidSource,
}

#[derive(Debug, Clone, Default)]
pub struct BanOptions {
	pub reason: Option<String>,
	pub duration: Option<std::time::Duration>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum PlayerAction {
	Op,
	Deop,
	Whitelist,
	Unwhitelist,
	Kick,
	Ban,
	Pardon,
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_runner_that_states_no_version_needs_a_restart() {
		let legacy = RunnerVersion::from_runner(None, false);
		assert_eq!(
			legacy,
			RunnerVersion { protocol: LEGACY_PROTOCOL, build: None, sandboxed: false, isolation_pending: false, restart_suggested: true }
		);
	}

	#[test]
	fn a_runner_on_the_current_protocol_keeps_running() {
		let current = RunnerVersion::from_runner(Some(RunnerInfo { protocol: PROTOCOL_VERSION, build: "0.3.3".into(), sandboxed: false }), false);
		assert!(!current.restart_suggested);
		assert_eq!(current.build.as_deref(), Some("0.3.3"));
	}

	#[test]
	fn an_unconfined_server_needs_a_restart_once_the_panel_isolates() {
		let unconfined = Some(RunnerInfo { protocol: PROTOCOL_VERSION, build: "0.3.4".into(), sandboxed: false });
		let pending = RunnerVersion::from_runner(unconfined, true);
		assert!(pending.isolation_pending && pending.restart_suggested);
		let confined = RunnerVersion::from_runner(Some(RunnerInfo { protocol: PROTOCOL_VERSION, build: "0.3.4".into(), sandboxed: true }), true);
		assert!(confined.sandboxed && !confined.restart_suggested);
	}
}
