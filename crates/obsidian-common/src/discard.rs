use std::path::{Path, PathBuf};

/// Deletes an unfinished file or folder when dropped, so a failed or cancelled step leaves nothing behind.
#[derive(Debug)]
pub struct Unfinished(PathBuf);

impl Unfinished {
	pub fn new(path: impl Into<PathBuf>) -> Self {
		Self(path.into())
	}

	pub fn path(&self) -> &Path {
		&self.0
	}

	/// Leaves the finished work where it is.
	pub fn keep(mut self) {
		self.0 = PathBuf::new();
	}

	/// Moves the finished work into place.
	pub async fn commit(self, target: &Path) -> std::io::Result<()> {
		tokio::fs::rename(&self.0, target).await
	}
}

impl Drop for Unfinished {
	fn drop(&mut self) {
		let Ok(metadata) = std::fs::symlink_metadata(&self.0) else { return };
		let _ = if metadata.is_dir() { std::fs::remove_dir_all(&self.0) } else { std::fs::remove_file(&self.0) };
	}
}
