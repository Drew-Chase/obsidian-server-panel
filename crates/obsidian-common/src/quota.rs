//! Disk quotas: limits on how much a set of folders may hold, such as the whole panel on a hosted account, one
//! user's servers or one server. They are process-wide, so every write that checks free space with
//! [`crate::ensure_room`], [`crate::disk::SpaceBudget`], [`crate::SpaceGuard`] or an unpacker also checks them.
//!
//! Usage is measured by walking the folders, which is too slow for every write, so it is refreshed in the
//! background. Writes allowed since the last measurement are added on top, so a burst of uploads between two
//! measurements cannot overshoot. A running server can still grow past its quota until the next check.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use bytesize::ByteSize;
use walkdir::WalkDir;

use crate::{CommonError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaScope {
	/// Names the scope in refusals, such as "this panel" or "the server Survival".
	pub label: String,
	pub roots: Vec<PathBuf>,
	pub limit: u64,
	pub used: u64,
}

#[derive(Debug)]
struct Scope {
	label: String,
	roots: Vec<PathBuf>,
	limit: u64,
	used: u64,
	pending: AtomicU64,
}

impl Scope {
	fn covers(&self, path: &Path) -> bool {
		self.roots.iter().any(|root| path.starts_with(root))
	}

	fn room(&self) -> u64 {
		self.limit.saturating_sub(self.used.saturating_add(self.pending.load(Ordering::Relaxed)))
	}
}

static SCOPES: RwLock<Vec<Arc<Scope>>> = RwLock::new(Vec::new());

/// Replaces every quota with freshly measured ones. Writes counted since the last measurement are dropped, since
/// `used` now includes them.
pub fn replace(scopes: Vec<QuotaScope>) {
	let scopes = scopes
		.into_iter()
		.map(|scope| {
			Arc::new(Scope {
				label: scope.label,
				roots: scope.roots.iter().map(|root| absolute(root)).collect(),
				limit: scope.limit,
				used: scope.used,
				pending: AtomicU64::new(0),
			})
		})
		.collect();
	*SCOPES.write().unwrap_or_else(PoisonError::into_inner) = scopes;
}

/// The quotas in force, with the writes allowed since they were measured counted as used.
pub fn current() -> Vec<QuotaScope> {
	SCOPES
		.read()
		.unwrap_or_else(PoisonError::into_inner)
		.iter()
		.map(|scope| QuotaScope {
			label: scope.label.clone(),
			roots: scope.roots.clone(),
			limit: scope.limit,
			used: scope.used.saturating_add(scope.pending.load(Ordering::Relaxed)),
		})
		.collect()
}

fn covering(path: &Path) -> Vec<Arc<Scope>> {
	let scopes = SCOPES.read().unwrap_or_else(PoisonError::into_inner);
	if scopes.is_empty() {
		return Vec::new();
	}
	let path = absolute(path);
	scopes.iter().filter(|scope| scope.covers(&path)).cloned().collect()
}

/// The least room any quota covering `path` has left, or `None` when no quota covers it.
pub fn room(path: &Path) -> Option<Room> {
	tightest(path, Scope::room)
}

/// Like [`room`], leaving out the writes claimed since the last measurement. A long job that claimed an estimate
/// first is then measured against the room it was allowed, not against its own claim.
pub(crate) fn measured_room(path: &Path) -> Option<Room> {
	tightest(path, |scope| scope.limit.saturating_sub(scope.used))
}

fn tightest(path: &Path, left: impl Fn(&Scope) -> u64) -> Option<Room> {
	least(&covering(path), left)
}

fn least(scopes: &[Arc<Scope>], left: impl Fn(&Scope) -> u64) -> Option<Room> {
	scopes
		.iter()
		.map(|scope| Room { left: left(scope), limit: scope.limit, label: scope.label.clone() })
		.min_by_key(|room| room.left)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Room {
	pub left: u64,
	pub limit: u64,
	pub label: String,
}

impl Room {
	pub fn check(&self, needed: u64, what: &str) -> Result<()> {
		if needed <= self.left {
			return Ok(());
		}
		Err(CommonError::InsufficientStorage(format!(
			"{what} needs {}, but {} has only {} left of its {} disk quota",
			ByteSize(needed),
			self.label,
			ByteSize(self.left),
			ByteSize(self.limit),
		)))
	}
}

/// Fails when `needed` more bytes under `path` would exceed a quota.
pub fn check(path: &Path, needed: u64, what: &str) -> Result<()> {
	room(path).map_or(Ok(()), |room| room.check(needed, what))
}

/// Like [`check`], then counts the bytes as used until the next measurement.
pub fn claim(path: &Path, needed: u64, what: &str) -> Result<()> {
	let scopes = covering(path);
	if let Some(room) = least(&scopes, Scope::room) {
		room.check(needed, what)?;
	}
	for scope in &scopes {
		scope.pending.fetch_add(needed, Ordering::Relaxed);
	}
	Ok(())
}

/// Bytes the files under `dir` hold. A missing folder holds nothing. Walks the folder, so call it off the async runtime.
pub fn dir_size(dir: &Path) -> u64 {
	WalkDir::new(dir)
		.into_iter()
		.filter_map(std::result::Result::ok)
		.filter(|entry| entry.file_type().is_file())
		.filter_map(|entry| entry.metadata().ok())
		.map(|metadata| metadata.len())
		.sum()
}

fn absolute(path: &Path) -> PathBuf {
	std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
#[path = "quota_tests.rs"]
mod tests;
