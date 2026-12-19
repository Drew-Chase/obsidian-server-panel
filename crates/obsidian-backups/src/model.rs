use chrono::{DateTime, Utc};
use obsidian_common::{InstanceId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub(crate) const PROGRESS_STEP: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SnapshotInfo {
	pub id: String,
	pub label: String,
	pub file_count: u64,
	pub size_bytes: u64,
	pub created_at: DateTime<Utc>,
	/// The manifest on disk cannot be read, so the snapshot can only be deleted.
	#[serde(default)]
	pub damaged: bool,
	/// Locked snapshots cannot be deleted, by hand or by retention and limits, until they are unlocked.
	#[serde(default)]
	pub locked: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TreeEntry {
	pub path: String,
	pub name: String,
	pub is_dir: bool,
	pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub struct RetentionPolicy {
	pub keep_hourly: u32,
	pub keep_daily: u32,
	pub keep_weekly: u32,
	pub keep_monthly: u32,
}

impl RetentionPolicy {
	pub fn is_disabled(&self) -> bool {
		self.keep_hourly == 0 && self.keep_daily == 0 && self.keep_weekly == 0 && self.keep_monthly == 0
	}
}

impl Default for RetentionPolicy {
	fn default() -> Self {
		Self { keep_hourly: 0, keep_daily: 7, keep_weekly: 4, keep_monthly: 3 }
	}
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct BackupPolicy {
	#[serde(flatten)]
	pub retention: RetentionPolicy,
	pub excludes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PruneReport {
	pub removed: Vec<String>,
	pub freed_bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, ToSchema)]
pub struct StoreStats {
	pub snapshots: u64,
	pub locked: u64,
	pub total_bytes: u64,
	pub stored_bytes: u64,
	pub dedup_ratio: f64,
}

/// What a deleted server was, saved next to its kept backups so they can become a new server.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ServerRecord {
	pub name: String,
	pub owner_id: Option<UserId>,
	pub loader: Option<String>,
	pub mc_version: Option<String>,
	pub loader_version: Option<String>,
	pub imported: bool,
	pub memory_min_mb: Option<u32>,
	pub memory_max_mb: Option<u32>,
	pub jvm_args: Option<String>,
	pub minecraft_args: Option<String>,
}

/// The backups a deleted server left behind.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ArchivedServer {
	pub key: String,
	pub instance_id: InstanceId,
	pub deleted_at: DateTime<Utc>,
	/// Missing for servers deleted before the panel kept this record.
	pub server: Option<ServerRecord>,
	pub snapshots: Vec<SnapshotInfo>,
	pub stored_bytes: u64,
}

/// Limits set by an administrator. `None` means unlimited.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct BackupLimits {
	/// Most backups kept, not counting the ones taken automatically before a restore.
	pub max_count: Option<u32>,
	/// Most disk space the backups may take, after deduplication.
	pub max_bytes: Option<u64>,
}

impl BackupLimits {
	pub fn is_unlimited(&self) -> bool {
		self.max_count.is_none() && self.max_bytes.is_none()
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
pub struct BackupUsage {
	pub count: u64,
	pub stored_bytes: u64,
}

/// The limits that apply to one server's backups, and how much of them is used.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct BackupQuota {
	pub server: BackupLimits,
	pub server_usage: BackupUsage,
	pub owner_id: UserId,
	/// Applies to all the servers the owner has, together.
	pub owner: BackupLimits,
	/// Only measured when the owner has a limit, because it walks the backups of every server they own.
	pub owner_usage: Option<BackupUsage>,
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct UserBackupQuota {
	pub limits: BackupLimits,
	pub usage: BackupUsage,
}

/// What a new backup does when it would go over a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverLimit {
	Refuse,
	/// Deletes the oldest unlocked backups of the same server until the new one fits.
	RemoveOldest,
}
