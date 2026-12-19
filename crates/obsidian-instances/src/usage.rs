use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use walkdir::WalkDir;

const FRESH_FOR: Duration = Duration::from_secs(5 * 60);

/// Folder sizes for the dashboard. Walking a world takes a while, so a size is reused for a few minutes.
#[derive(Debug, Clone, Default)]
pub struct DirSizes {
	cache: Arc<Mutex<HashMap<PathBuf, (Instant, u64)>>>,
}

impl DirSizes {
	pub async fn size(&self, dir: &Path) -> u64 {
		if let Some(bytes) = self.fresh(dir) {
			return bytes;
		}
		let walked = dir.to_path_buf();
		let bytes = tokio::task::spawn_blocking(move || walk(&walked)).await.unwrap_or(0);
		self.cache.lock().unwrap_or_else(PoisonError::into_inner).insert(dir.to_path_buf(), (Instant::now(), bytes));
		bytes
	}

	fn fresh(&self, dir: &Path) -> Option<u64> {
		let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
		cache.get(dir).filter(|(at, _)| at.elapsed() < FRESH_FOR).map(|(_, bytes)| *bytes)
	}
}

fn walk(dir: &Path) -> u64 {
	WalkDir::new(dir)
		.into_iter()
		.filter_map(Result::ok)
		.filter(|entry| entry.file_type().is_file())
		.filter_map(|entry| entry.metadata().ok())
		.map(|metadata| metadata.len())
		.sum()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn sizes_are_summed_and_reused() {
		let dir = tempfile::tempdir().unwrap();
		std::fs::create_dir(dir.path().join("world")).unwrap();
		std::fs::write(dir.path().join("world/level.dat"), [0u8; 100]).unwrap();
		std::fs::write(dir.path().join("server.properties"), [0u8; 20]).unwrap();
		let sizes = DirSizes::default();
		assert_eq!(sizes.size(dir.path()).await, 120);
		std::fs::write(dir.path().join("extra"), [0u8; 5]).unwrap();
		assert_eq!(sizes.size(dir.path()).await, 120);
	}

	#[tokio::test]
	async fn a_missing_folder_is_empty() {
		assert_eq!(DirSizes::default().size(Path::new("/nonexistent/obsidian-test")).await, 0);
	}
}
