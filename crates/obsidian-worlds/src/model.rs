use obsidian_backups::SnapshotInfo;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorldList {
	/// The `level-name` the server loads.
	pub active: String,
	/// Whether the active world has been generated. The server generates a missing one on its next start.
	pub active_exists: bool,
	/// `level-seed` from server.properties, used when the server generates a world.
	pub seed: String,
	pub worlds: Vec<WorldInfo>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorldInfo {
	pub name: String,
	/// The world folder first, then the `_nether` and `_the_end` folders Bukkit-based servers keep beside it.
	pub folders: Vec<String>,
	pub size_bytes: u64,
	/// Unix seconds of the last save, from `level.dat`.
	pub modified: i64,
	pub active: bool,
	pub level: Option<LevelSummary>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
pub struct LevelSummary {
	pub level_name: Option<String>,
	pub version: Option<String>,
	/// A string, because a 64-bit seed does not survive a JSON number in the browser.
	pub seed: Option<String>,
	/// Unix milliseconds.
	pub last_played: Option<i64>,
	pub game_mode: Option<String>,
	pub hardcore: bool,
}

fn backup_first() -> bool {
	true
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ImportWorldRequest {
	/// An upload session made under `/instances/{id}/worlds/uploads` and finalized.
	pub upload_id: String,
	/// Folder name of the new world.
	pub name: String,
	/// Replace a world with the same name instead of failing.
	#[serde(default)]
	pub replace: bool,
	/// Make the server load the world.
	#[serde(default)]
	pub activate: bool,
	#[serde(default = "backup_first")]
	pub backup: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResetWorldRequest {
	/// The seed the new world is generated from. Empty picks a random one.
	#[serde(default)]
	pub seed: String,
	#[serde(default = "backup_first")]
	pub backup: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateWorldRequest {
	pub name: String,
	#[serde(default)]
	pub seed: String,
	#[serde(default = "backup_first")]
	pub backup: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WorldBackupOption {
	#[serde(default = "backup_first")]
	pub backup: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorldTaskStarted {
	pub task_id: u64,
}

/// What a finished change did, so the caller can refresh what depends on the world.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorldOutcome {
	pub active: String,
	/// The world the server loads is not the one it loaded before.
	pub active_changed: bool,
	/// A world whose folders were removed or replaced.
	pub replaced: Option<String>,
	pub snapshot: Option<SnapshotInfo>,
}
