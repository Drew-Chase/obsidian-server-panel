//! Copies a server folder for a clone. Files are reflinked where the file system can share their blocks, so a clone
//! of a large world on Btrfs, XFS or APFS takes no extra space until either copy changes.

use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use obsidian_backups::excludes_matcher;
use obsidian_common::{ByteProgress, CommonError, Result, TaskHandle, disk};

struct Item {
	source: PathBuf,
	relative: PathBuf,
	dir: bool,
	size: u64,
}

/// Copies `source` into `target`, leaving out what `excludes` matches. Links are skipped, as in backups.
pub fn copy_tree(source: &Path, target: &Path, excludes: &[String], task: &TaskHandle) -> Result<u64> {
	let items = scan(source, excludes)?;
	let total: u64 = items.iter().map(|item| item.size).sum();
	fs::create_dir_all(target)?;
	disk::ensure_room(target, total, "this copy")?;
	let mut progress = ByteProgress::new(task, total);
	for item in items {
		let dest = target.join(&item.relative);
		if item.dir {
			fs::create_dir_all(&dest)?;
			continue;
		}
		if let Some(parent) = dest.parent() {
			fs::create_dir_all(parent)?;
		}
		match reflink_copy::reflink_or_copy(&item.source, &dest) {
			Ok(_) => {}
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
			Err(error) => return Err(error.into()),
		}
		progress.advance(item.size, &item.relative.to_string_lossy())?;
	}
	progress.finish("Copied the files");
	Ok(total)
}

fn scan(source: &Path, excludes: &[String]) -> Result<Vec<Item>> {
	let rules = excludes_matcher(source, excludes)?;
	let walker = WalkBuilder::new(source)
		.standard_filters(false)
		.filter_entry(move |entry| {
			let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
			!rules.matched_path_or_any_parents(entry.path(), is_dir).is_ignore()
		})
		.build();
	let mut items = Vec::new();
	for entry in walker {
		let entry = entry.map_err(|error| CommonError::Other(error.to_string()))?;
		let Some(kind) = entry.file_type() else { continue };
		if entry.depth() == 0 || kind.is_symlink() || !(kind.is_dir() || kind.is_file()) {
			continue;
		}
		let relative = entry.path().strip_prefix(source).map_err(|error| CommonError::Other(error.to_string()))?.to_path_buf();
		let size = if kind.is_file() { entry.metadata().map_or(0, |metadata| metadata.len()) } else { 0 };
		items.push(Item { source: entry.into_path(), relative, dir: kind.is_dir(), size });
	}
	Ok(items)
}

#[cfg(test)]
mod tests {
	use obsidian_common::{EventBus, TaskRegistry};

	use super::*;

	#[test]
	fn copies_everything_but_the_excluded_files() {
		let dir = tempfile::tempdir().unwrap();
		let (source, target) = (dir.path().join("a"), dir.path().join("b"));
		for (path, bytes) in [("mods/x.jar", &b"jar"[..]), ("world/level.dat", b"lvl"), ("logs/latest.log", b"log")] {
			fs::create_dir_all(source.join(path).parent().unwrap()).unwrap();
			fs::write(source.join(path), bytes).unwrap();
		}
		fs::create_dir_all(source.join("empty")).unwrap();
		let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
		let copied = copy_tree(&source, &target, &["/logs/".into(), "/world/".into()], &task).unwrap();
		assert_eq!(copied, 3);
		assert_eq!(fs::read(target.join("mods/x.jar")).unwrap(), b"jar");
		assert!(target.join("empty").is_dir());
		assert!(!target.join("world").exists() && !target.join("logs").exists());
		assert_eq!(fs::read(source.join("world/level.dat")).unwrap(), b"lvl", "the source is untouched");
	}

	#[test]
	fn a_cancelled_copy_stops() {
		let dir = tempfile::tempdir().unwrap();
		let source = dir.path().join("a");
		fs::create_dir_all(&source).unwrap();
		fs::write(source.join("one"), b"1").unwrap();
		let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
		task.cancel();
		assert!(matches!(copy_tree(&source, &dir.path().join("b"), &[], &task), Err(CommonError::Cancelled)));
	}
}
