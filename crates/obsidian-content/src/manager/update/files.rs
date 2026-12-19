use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result};

use crate::manager::DISABLED_SUFFIX;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Slot {
	Staged,
	Previous,
}

impl Slot {
	fn folder(self) -> &'static str {
		match self {
			Self::Staged => "staged",
			Self::Previous => "previous",
		}
	}
}

pub(crate) fn slot_dir(instance_dir: &Path, slot: Slot, mod_id: i64) -> PathBuf {
	instance_dir
		.join(".obsidian")
		.join("content")
		.join(slot.folder())
		.join(mod_id.to_string())
}

pub(crate) fn with_state(base: &str, enabled: bool) -> String {
	if enabled {
		base.to_owned()
	} else {
		format!("{base}{DISABLED_SUFFIX}")
	}
}

pub(crate) fn plain(filename: &str) -> &str {
	filename.strip_suffix(DISABLED_SUFFIX).unwrap_or(filename)
}

pub(crate) async fn clear_dir(path: &Path) -> Result<()> {
	match tokio::fs::remove_dir_all(path).await {
		Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
		_ => Ok(()),
	}
}

pub(crate) async fn fresh_dir(path: &Path) -> Result<()> {
	clear_dir(path).await?;
	tokio::fs::create_dir_all(path).await?;
	Ok(())
}

pub(crate) async fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
	match tokio::fs::rename(from, to).await {
		Err(error) if error.kind() == ErrorKind::CrossesDevices => {
			tokio::fs::copy(from, to).await?;
			tokio::fs::remove_file(from).await
		}
		other => other,
	}
}

pub(crate) async fn swap_files(staging: &Path, old_path: &Path, new_path: &Path, keep_old_at: Option<&Path>) -> Result<bool> {
	let backup = keep_old_at
		.map(Path::to_path_buf)
		.unwrap_or_else(|| old_path.with_file_name(format!("{}.bak", file_label(old_path))));
	let had_old = match move_file(old_path, &backup).await {
		Ok(()) => true,
		Err(error) if error.kind() == ErrorKind::NotFound => false,
		Err(error) => return Err(replace_error(error, old_path)),
	};
	if let Err(error) = tokio::fs::rename(staging, new_path).await {
		if had_old {
			let _ = move_file(&backup, old_path).await;
		}
		return Err(replace_error(error, new_path));
	}
	if had_old && keep_old_at.is_none() {
		let _ = tokio::fs::remove_file(&backup).await;
	}
	Ok(had_old)
}

fn replace_error(error: std::io::Error, path: &Path) -> CommonError {
	if matches!(error.raw_os_error(), Some(32 | 33)) {
		CommonError::Conflict(format!("{} is in use; stop the server before changing it", file_label(path)))
	} else {
		error.into()
	}
}

fn file_label(path: &Path) -> &str {
	path.file_name().and_then(|name| name.to_str()).unwrap_or("the file")
}

#[cfg(test)]
mod tests {
	use super::swap_files;

	#[tokio::test]
	async fn replaces_the_old_file_and_leaves_no_backup() {
		let dir = tempfile::tempdir().unwrap();
		let old = dir.path().join("mod-1.jar");
		let new = dir.path().join("mod-2.jar");
		let staging = dir.path().join("mod-2.jar.part");
		std::fs::write(&old, b"old").unwrap();
		std::fs::write(&staging, b"new").unwrap();
		assert!(swap_files(&staging, &old, &new, None).await.unwrap());
		assert!(!old.exists());
		assert!(!staging.exists());
		assert_eq!(std::fs::read(&new).unwrap(), b"new");
		assert!(!dir.path().join("mod-1.jar.bak").exists());
	}

	#[tokio::test]
	async fn replaces_in_place_when_the_name_is_unchanged() {
		let dir = tempfile::tempdir().unwrap();
		let jar = dir.path().join("mod.jar");
		let staging = dir.path().join("mod.jar.part");
		std::fs::write(&jar, b"old").unwrap();
		std::fs::write(&staging, b"new").unwrap();
		swap_files(&staging, &jar, &jar, None).await.unwrap();
		assert_eq!(std::fs::read(&jar).unwrap(), b"new");
		assert!(!dir.path().join("mod.jar.bak").exists());
	}

	#[tokio::test]
	async fn a_missing_old_file_still_installs_the_new_one() {
		let dir = tempfile::tempdir().unwrap();
		let old = dir.path().join("gone.jar");
		let new = dir.path().join("new.jar");
		let staging = dir.path().join("new.jar.part");
		std::fs::write(&staging, b"new").unwrap();
		assert!(!swap_files(&staging, &old, &new, None).await.unwrap());
		assert_eq!(std::fs::read(&new).unwrap(), b"new");
	}

	#[tokio::test]
	async fn the_old_file_can_be_kept_elsewhere() {
		let dir = tempfile::tempdir().unwrap();
		let old = dir.path().join("mod-1.jar");
		let new = dir.path().join("mod-2.jar");
		let staging = dir.path().join("mod-2.jar.part");
		let kept = dir.path().join("kept.jar");
		std::fs::write(&old, b"old").unwrap();
		std::fs::write(&staging, b"new").unwrap();
		swap_files(&staging, &old, &new, Some(&kept)).await.unwrap();
		assert_eq!(std::fs::read(&kept).unwrap(), b"old");
		assert_eq!(std::fs::read(&new).unwrap(), b"new");
	}
}
