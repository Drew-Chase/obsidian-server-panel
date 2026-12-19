use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bytesize::ByteSize;

use crate::quota::{self, Room};
use crate::{CommonError, Result};

const MIB: u64 = 1024 * 1024;
const RESERVE_MIN: u64 = 256 * MIB;
const RESERVE_MAX: u64 = 2048 * MIB;
const GUARD_STEP: u64 = 64 * MIB;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
	pub total: u64,
	pub available: u64,
}

/// Space left on the volume that holds `path`. A path that does not exist yet is measured through its nearest existing parent.
pub fn space(path: &Path) -> std::io::Result<DiskSpace> {
	let stats = fs4::statvfs(nearest_existing(path))?;
	Ok(DiskSpace { total: stats.total_space(), available: stats.available_space() })
}

/// Identifies the volume holding `path`, so locations on one disk are counted once.
pub fn volume_id(path: &Path) -> String {
	let existing = nearest_existing(path);
	#[cfg(unix)]
	if let Ok(metadata) = std::fs::metadata(&existing) {
		return std::os::unix::fs::MetadataExt::dev(&metadata).to_string();
	}
	let resolved = std::fs::canonicalize(&existing).unwrap_or(existing);
	resolved.components().next().map(|part| part.as_os_str().to_string_lossy().into_owned()).unwrap_or_default()
}

/// Free space kept back on a volume so running servers can still save their worlds.
pub fn reserve(total: u64) -> u64 {
	(total / 50).clamp(RESERVE_MIN, RESERVE_MAX)
}

/// Fails when a job that needs `needed` more bytes would leave less than the reserve free, or exceed a disk quota.
/// A volume that cannot be measured never blocks the job. The bytes count against the quotas until they are measured again.
pub fn ensure_room(path: &Path, needed: u64, what: &str) -> Result<()> {
	SpaceBudget::new(path, what).check(needed)?;
	quota::claim(path, needed, what)
}

/// Like [`ensure_room`] with a caller-chosen floor, for writes that matter more than the reserve. Quotas do not apply.
pub fn ensure_room_above(path: &Path, needed: u64, floor: u64, what: &str) -> Result<()> {
	SpaceBudget::with_floor(path, floor, what).check(needed)
}

/// Free space and quota room measured once, for writes whose size is only known as they go.
#[derive(Debug, Clone)]
pub struct SpaceBudget<'a> {
	space: Option<DiskSpace>,
	floor: Option<u64>,
	quota: Option<Room>,
	what: &'a str,
}

impl<'a> SpaceBudget<'a> {
	pub fn new(path: &Path, what: &'a str) -> Self {
		Self { space: space(path).ok(), floor: None, quota: quota::room(path), what }
	}

	pub fn with_floor(path: &Path, floor: u64, what: &'a str) -> Self {
		Self { space: space(path).ok(), floor: Some(floor), quota: None, what }
	}

	/// Fails when `bytes` in total would leave less than the floor free or exceed a disk quota.
	pub fn check(&self, bytes: u64) -> Result<()> {
		if let Some(quota) = &self.quota {
			quota.check(bytes, self.what)?;
		}
		let Some(space) = self.space else { return Ok(()) };
		let floor = self.floor.unwrap_or_else(|| reserve(space.total));
		if bytes.saturating_add(floor) > space.available {
			return Err(no_space(self.what, bytes, space.available, floor));
		}
		Ok(())
	}
}

pub(crate) fn no_space(what: &str, needed: u64, free: u64, floor: u64) -> CommonError {
	CommonError::InsufficientStorage(format!(
		"not enough disk space for {what}: {} needed, {} free, and {} is kept free for running servers",
		ByteSize(needed),
		ByteSize(free),
		ByteSize(floor),
	))
}

/// Watches a long write that cannot know its final size, such as backing up or downloading.
/// Every [`GUARD_STEP`] bytes it looks at the disk again and stops the job before the disk is full. It also stops
/// a job that writes more than the quotas had room for when it began.
pub struct SpaceGuard {
	path: PathBuf,
	what: &'static str,
	since_check: AtomicU64,
	written: AtomicU64,
	quota: Option<Room>,
}

impl SpaceGuard {
	pub fn new(path: impl Into<PathBuf>, what: &'static str) -> Self {
		let path = path.into();
		let quota = quota::measured_room(&path);
		Self { path, what, since_check: AtomicU64::new(0), written: AtomicU64::new(0), quota }
	}

	pub fn wrote(&self, bytes: u64) -> Result<()> {
		let written = self.written.fetch_add(bytes, Ordering::Relaxed) + bytes;
		let total = self.since_check.fetch_add(bytes, Ordering::Relaxed) + bytes;
		if total < GUARD_STEP {
			return Ok(());
		}
		self.since_check.store(0, Ordering::Relaxed);
		if let Some(quota) = &self.quota {
			quota.check(written, self.what)?;
		}
		let Ok(space) = space(&self.path) else { return Ok(()) };
		if space.available >= reserve(space.total) / 2 {
			return Ok(());
		}
		Err(CommonError::InsufficientStorage(format!(
			"the disk ran out of space while {}: only {} is free",
			self.what,
			ByteSize(space.available),
		)))
	}
}

fn nearest_existing(path: &Path) -> PathBuf {
	path.ancestors().find(|candidate| std::fs::symlink_metadata(candidate).is_ok()).map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reserve_scales_with_the_volume_within_bounds() {
		assert_eq!(reserve(1024 * MIB), RESERVE_MIN);
		assert_eq!(reserve(50 * 1024 * MIB), 1024 * MIB);
		assert_eq!(reserve(10_000 * 1024 * MIB), RESERVE_MAX);
	}

	fn budget(available: u64, floor: u64) -> SpaceBudget<'static> {
		SpaceBudget { space: Some(DiskSpace { total: 100 * MIB, available }), floor: Some(floor), quota: None, what: "a test" }
	}

	#[test]
	fn a_budget_keeps_its_floor_free() {
		assert!(budget(50 * MIB, 20 * MIB).check(30 * MIB).is_ok());
		let error = budget(50 * MIB, 20 * MIB).check(31 * MIB).unwrap_err();
		assert!(matches!(error, CommonError::InsufficientStorage(_)));
		assert!(error.to_string().contains("a test"));
	}

	#[test]
	fn a_budget_survives_overflow() {
		assert!(budget(50 * MIB, 20 * MIB).check(u64::MAX).is_err());
	}

	#[test]
	fn an_unmeasurable_volume_never_blocks() {
		let unknown = SpaceBudget { space: None, floor: None, quota: None, what: "a test" };
		assert!(unknown.check(u64::MAX).is_ok());
	}

	#[test]
	fn a_new_folder_is_measured_through_its_parent() {
		let dir = tempfile::tempdir().unwrap();
		let deep = dir.path().join("a/b/c");
		assert_eq!(space(&deep).unwrap(), space(dir.path()).unwrap());
		assert_eq!(volume_id(&deep), volume_id(dir.path()));
	}

	#[test]
	fn the_guard_passes_small_writes_without_measuring() {
		let guard = SpaceGuard::new("/nonexistent/obsidian-test", "testing");
		assert!(guard.wrote(GUARD_STEP - 1).is_ok());
	}
}
