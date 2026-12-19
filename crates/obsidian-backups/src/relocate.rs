use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, InstanceId, Result, TaskHandle, ensure_room, volume_id};
use walkdir::WalkDir;

use crate::archive::DELETED_DIR;
use crate::chunks::dir_size;
use crate::store::TEMPLATES_DIR;

const REPORT_STEP: f32 = 0.005;

/// Creates `target` and checks that backups can live there.
pub(crate) fn prepare(current: &Path, target: &Path, move_existing: bool) -> Result<PathBuf> {
	if !target.is_absolute() {
		return Err(CommonError::Invalid("the backup folder must be an absolute path".into()));
	}
	fs::create_dir_all(target)?;
	let target = dunce::canonicalize(target)?;
	let current = dunce::canonicalize(current)?;
	if target == current {
		return Err(CommonError::Invalid("backups are already stored in that folder".into()));
	}
	if target.starts_with(&current) || current.starts_with(&target) {
		return Err(CommonError::Invalid(
			"the new backup folder cannot be inside the current one, or contain it".into(),
		));
	}
	tempfile::tempfile_in(&target)
		.map_err(|error| CommonError::Invalid(format!("the panel cannot write to {}: {error}", target.display())))?;
	if move_existing
		&& let Some(clash) = movable_dirs(&current)?.into_iter().find(|dir| target.join(dir).exists())
	{
		return Err(CommonError::Conflict(format!(
			"{} already holds backups named {}",
			target.display(),
			clash.display()
		)));
	}
	Ok(target)
}

/// The folders a move carries over, relative to `root`: each server's backups, each kept set of a deleted server and
/// the server templates.
fn movable_dirs(root: &Path) -> Result<Vec<PathBuf>> {
	let mut dirs: Vec<PathBuf> = instance_dirs(root)?.iter().map(|dir| PathBuf::from(name(dir))).collect();
	let deleted = root.join(DELETED_DIR);
	if deleted.is_dir() {
		for entry in fs::read_dir(&deleted)? {
			let entry = entry?;
			if entry.file_type()?.is_dir() {
				dirs.push(Path::new(DELETED_DIR).join(entry.file_name()));
			}
		}
	}
	if root.join(TEMPLATES_DIR).is_dir() {
		dirs.push(PathBuf::from(TEMPLATES_DIR));
	}
	Ok(dirs)
}

pub(crate) fn instance_dirs(root: &Path) -> Result<Vec<PathBuf>> {
	let mut dirs = Vec::new();
	for entry in fs::read_dir(root)? {
		let entry = entry?;
		let is_instance = entry.file_name().to_str().is_some_and(|name| name.parse::<InstanceId>().is_ok());
		if is_instance && entry.file_type()?.is_dir() {
			dirs.push(entry.path());
		}
	}
	Ok(dirs)
}

enum Moved {
	Renamed,
	Copied,
}

/// Moves every server's backups from `from` to `to`. Nothing is deleted from `from` until all of them have arrived,
/// and a failure puts back what was already moved.
pub(crate) fn move_all(from: &Path, to: &Path, task: &TaskHandle) -> Result<()> {
	let dirs = movable_dirs(from)?;
	let total: u64 = dirs.iter().map(|dir| dir_size(&from.join(dir))).sum();
	if volume_id(from) != volume_id(to) {
		ensure_room(to, total, "moving the backups")?;
	}
	let mut progress = Progress::new(task, total);
	let mut moved: Vec<(PathBuf, PathBuf, Moved)> = Vec::with_capacity(dirs.len());
	for relative in dirs {
		let (source, dest) = (from.join(&relative), to.join(&relative));
		if let Some(parent) = dest.parent()
			&& let Err(error) = fs::create_dir_all(parent)
		{
			roll_back(&moved);
			return Err(error.into());
		}
		match transfer(&source, &dest, &mut progress) {
			Ok(how) => moved.push((source, dest, how)),
			Err(error) => {
				roll_back(&moved);
				return Err(error);
			}
		}
	}
	for (source, _, how) in moved {
		if matches!(how, Moved::Copied)
			&& let Err(error) = fs::remove_dir_all(&source)
		{
			tracing::warn!(%error, path = %source.display(), "could not remove the old copy of moved backups");
		}
	}
	let _ = fs::remove_dir(from.join(DELETED_DIR));
	let _ = fs::remove_dir(from);
	Ok(())
}

fn transfer(source: &Path, dest: &Path, progress: &mut Progress) -> Result<Moved> {
	progress.task.check_cancelled()?;
	if fs::rename(source, dest).is_ok() {
		progress.advance(dir_size(dest));
		return Ok(Moved::Renamed);
	}
	match copy_tree(source, dest, progress) {
		Ok(()) => Ok(Moved::Copied),
		Err(error) => {
			let _ = fs::remove_dir_all(dest);
			Err(error)
		}
	}
}

fn copy_tree(source: &Path, dest: &Path, progress: &mut Progress) -> Result<()> {
	for entry in WalkDir::new(source) {
		let entry = entry.map_err(io::Error::from)?;
		let relative = entry.path().strip_prefix(source).map_err(|error| CommonError::Other(error.to_string()))?;
		let target = dest.join(relative);
		if entry.file_type().is_dir() {
			fs::create_dir_all(&target)?;
		} else if entry.file_type().is_file() {
			progress.task.check_cancelled()?;
			let bytes = fs::copy(entry.path(), &target)?;
			OpenOptions::new().write(true).open(&target)?.sync_all()?;
			progress.advance(bytes);
		}
	}
	Ok(())
}

fn roll_back(moved: &[(PathBuf, PathBuf, Moved)]) {
	for (source, dest, how) in moved {
		let outcome = match how {
			Moved::Renamed => fs::rename(dest, source),
			Moved::Copied => fs::remove_dir_all(dest),
		};
		if let Err(error) = outcome {
			tracing::error!(%error, path = %dest.display(), "could not undo a partly moved backup folder");
		}
	}
}

fn name(dir: &Path) -> &std::ffi::OsStr {
	dir.file_name().unwrap_or_default()
}

struct Progress<'a> {
	task: &'a TaskHandle,
	total: u64,
	done: u64,
	reported: f32,
}

impl<'a> Progress<'a> {
	fn new(task: &'a TaskHandle, total: u64) -> Self {
		task.progress(0.0, "Moving backups");
		Self { task, total: total.max(1), done: 0, reported: 0.0 }
	}

	fn advance(&mut self, bytes: u64) {
		self.done += bytes;
		let fraction = self.done as f32 / self.total as f32;
		if fraction - self.reported >= REPORT_STEP {
			self.reported = fraction;
			self.task.progress(fraction, "Moving backups");
		}
	}
}

#[cfg(test)]
mod tests {
	use obsidian_common::{EventBus, TaskRegistry};

	use super::*;

	#[test]
	fn copying_keeps_every_file_and_cancels_cleanly() -> Result<()> {
		let dir = tempfile::tempdir()?;
		let source = dir.path().join("1");
		fs::create_dir_all(source.join("chunks/ab"))?;
		fs::write(source.join("chunks/ab/abcd"), vec![1u8; 300])?;
		fs::write(source.join("snapshots.json"), b"{}")?;
		let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
		let dest = dir.path().join("copy");
		let mut progress = Progress::new(&task, dir_size(&source));
		copy_tree(&source, &dest, &mut progress)?;
		assert_eq!(fs::read(dest.join("chunks/ab/abcd"))?, vec![1u8; 300]);
		assert_eq!(progress.done, 302);

		task.cancel();
		let again = dir.path().join("again");
		assert!(matches!(transfer(&source, &again, &mut progress), Err(CommonError::Cancelled)));
		assert!(source.exists() && !again.exists());
		Ok(())
	}
}
