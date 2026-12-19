//! Finds the worlds in a server folder: top-level folders that hold a `level.dat`.

use std::collections::BTreeSet;
use std::path::{Component, Path};
use std::time::UNIX_EPOCH;

use obsidian_common::Result;
use walkdir::WalkDir;

use crate::level::{self, LEVEL_DAT};
use crate::model::WorldInfo;
use crate::name::{WORK_PREFIX, companion_base, folder_names};

/// The active world first, then the rest by name.
pub(crate) fn worlds(dir: &Path, active: &str) -> Result<Vec<WorldInfo>> {
	let names = world_folders(dir)?;
	let mut worlds: Vec<WorldInfo> = names
		.iter()
		.filter(|name| companion_base(name).is_none_or(|base| !names.contains(base)))
		.map(|name| describe(dir, name, active))
		.collect();
	worlds.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.name.cmp(&b.name)));
	Ok(worlds)
}

/// Every folder that belongs to a world: each world folder and the Nether and End folders beside it.
pub fn all_world_folders(dir: &Path) -> Result<BTreeSet<String>> {
	let worlds = world_folders(dir)?;
	Ok(worlds.iter().flat_map(|name| existing_folders(dir, name)).collect())
}

/// The folders a world named `name` has on disk, the world folder first.
pub(crate) fn existing_folders(dir: &Path, name: &str) -> Vec<String> {
	folder_names(name).into_iter().filter(|folder| is_real_dir(&dir.join(folder))).collect()
}

pub(crate) fn has_level(dir: &Path, name: &str) -> bool {
	is_real_dir(&dir.join(name)) && dir.join(name).join(LEVEL_DAT).is_file()
}

/// A world listed on its own: a plain folder name with a `level.dat`, and not the Nether or End folder of another world.
pub(crate) fn is_world(dir: &Path, name: &str) -> bool {
	is_plain(name) && has_level(dir, name) && companion_base(name).is_none_or(|base| !has_level(dir, base))
}

/// One folder directly inside the server folder, so a name can never reach another folder.
pub(crate) fn is_plain(name: &str) -> bool {
	let mut components = Path::new(name).components();
	matches!(components.next(), Some(Component::Normal(part)) if part == name)
		&& components.next().is_none()
		&& !name.contains(['/', '\\'])
}

fn world_folders(dir: &Path) -> Result<BTreeSet<String>> {
	let mut names = BTreeSet::new();
	let Ok(entries) = std::fs::read_dir(dir) else { return Ok(names) };
	for entry in entries {
		let entry = entry?;
		let Ok(name) = entry.file_name().into_string() else { continue };
		if !name.starts_with(WORK_PREFIX) && entry.file_type()?.is_dir() && entry.path().join(LEVEL_DAT).is_file() {
			names.insert(name);
		}
	}
	Ok(names)
}

fn describe(dir: &Path, name: &str, active: &str) -> WorldInfo {
	let folders = existing_folders(dir, name);
	let level_dat = dir.join(name).join(LEVEL_DAT);
	WorldInfo {
		name: name.to_owned(),
		size_bytes: folders.iter().map(|folder| folder_size(&dir.join(folder))).sum(),
		folders,
		modified: modified_secs(&level_dat),
		active: name == active,
		level: level::read(&level_dat),
	}
}

fn folder_size(path: &Path) -> u64 {
	WalkDir::new(path)
		.follow_links(false)
		.into_iter()
		.filter_map(|entry| entry.ok())
		.filter(|entry| entry.file_type().is_file())
		.filter_map(|entry| entry.metadata().ok())
		.map(|metadata| metadata.len())
		.sum()
}

fn modified_secs(path: &Path) -> i64 {
	std::fs::metadata(path)
		.and_then(|metadata| metadata.modified())
		.ok()
		.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
		.map_or(0, |duration| duration.as_secs() as i64)
}

fn is_real_dir(path: &Path) -> bool {
	std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}
