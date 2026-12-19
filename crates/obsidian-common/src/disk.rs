use std::fs;
use std::path::Path;

use bytesize::ByteSize;

use crate::{CommonError, Result};

/// Left free so the server can still write logs and save its world after a large write.
pub const DISK_RESERVE: u64 = 256 << 20;

/// Free space on the disk that holds `path`, or would hold it once created.
pub fn available_space(path: &Path) -> Result<u64> {
	let mut probe = path;
	while fs::symlink_metadata(probe).is_err() {
		probe = probe
			.parent()
			.ok_or_else(|| CommonError::NotFound(format!("no folder exists above {}", path.display())))?;
	}
	Ok(fs4::available_space(probe)?)
}

/// Fails when writing `bytes` under `path` would leave less than [`DISK_RESERVE`] free.
pub fn ensure_space(path: &Path, bytes: u64) -> Result<()> {
	SpaceBudget::new(path)?.check(bytes)
}

/// Free space measured once, for writes whose size is only known as they go.
#[derive(Debug, Clone, Copy)]
pub struct SpaceBudget {
	free: u64,
}

impl SpaceBudget {
	pub fn new(path: &Path) -> Result<Self> {
		Ok(Self { free: available_space(path)? })
	}

	/// Fails when `bytes` in total would leave less than [`DISK_RESERVE`] free.
	pub fn check(&self, bytes: u64) -> Result<()> {
		if bytes.saturating_add(DISK_RESERVE) > self.free {
			return Err(no_space(bytes, self.free, DISK_RESERVE));
		}
		Ok(())
	}
}

pub(crate) fn no_space(needed: u64, free: u64, reserve: u64) -> CommonError {
	CommonError::Conflict(format!(
		"not enough disk space: this needs {} but {} is free, and {} is kept free for the server",
		ByteSize(needed),
		ByteSize(free),
		ByteSize(reserve)
	))
}
