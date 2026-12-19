use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

use crate::model::SnapshotInfo;

/// A backup copied to off-site storage.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OffsiteSnapshot {
	pub id: String,
	pub label: String,
	pub file_count: u64,
	pub size_bytes: u64,
	pub created_at: DateTime<Utc>,
	pub uploaded_at: DateTime<Utc>,
	/// The backup is also in this panel's backup folder.
	pub local: bool,
}

impl OffsiteSnapshot {
	pub(crate) fn info(&self) -> SnapshotInfo {
		SnapshotInfo {
			id: self.id.clone(),
			label: self.label.clone(),
			file_count: self.file_count,
			size_bytes: self.size_bytes,
			created_at: self.created_at,
			damaged: false,
			locked: false,
		}
	}
}

/// The off-site copies of one server's backups.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OffsiteListing {
	/// Off-site storage is set up for the panel.
	pub configured: bool,
	/// New manual and scheduled backups are copied off-site on their own.
	pub auto_upload: bool,
	pub snapshots: Vec<OffsiteSnapshot>,
	/// Why the bucket could not be checked, in which case the list shows what the panel last saw.
	pub error: Option<String>,
}

/// The outcome of a connection test.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OffsiteCheck {
	/// The bucket already holds backups encrypted with this passphrase.
	pub existing: bool,
	/// How long writing, reading back and deleting a test object took.
	pub round_trip_ms: u64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OffsiteState {
	pub configured: bool,
	/// The bucket was reached and the passphrase unlocked it.
	pub connected: bool,
	/// The last reason the bucket could not be used.
	pub error: Option<String>,
}
