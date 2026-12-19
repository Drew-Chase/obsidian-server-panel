//! Unpacks an uploaded world. The world is the shallowest folder with a `level.dat`; the `_nether` and `_the_end` folders
//! beside it come along. Everything else in the archive, such as the rest of a server, is left out.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result};
use zip::ZipArchive;

use crate::level::LEVEL_DAT;
use crate::name::{COMPANION_SUFFIXES, companion_base};

/// Where each part of the world was unpacked, relative to the staging folder.
pub(crate) const STAGED: [&str; 3] = ["world", "nether", "the_end"];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Layout {
	/// Archive folders of the world, its Nether and its End, in the order of `STAGED`.
	pub(crate) roots: [Option<PathBuf>; 3],
}

pub(crate) fn unpack(archive: &Path, staging: &Path, progress: impl FnMut(f32)) -> Result<Layout> {
	let mut zip = ZipArchive::new(File::open(archive)?).map_err(invalid)?;
	let layout = layout(&mut zip)?;
	extract(&mut zip, &layout, staging, progress)?;
	Ok(layout)
}

pub(crate) fn layout<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<Layout> {
	let mut levels = Vec::new();
	let mut folders = Vec::new();
	for index in 0..zip.len() {
		let entry = zip.by_index(index).map_err(invalid)?;
		let Some(path) = entry.enclosed_name() else { continue };
		if path.file_name().is_some_and(|name| name == LEVEL_DAT) && !entry.is_dir() {
			levels.push(path.parent().map(Path::to_path_buf).unwrap_or_default());
		}
		folders.push(path);
	}
	let main = levels
		.into_iter()
		.min_by_key(|root| (is_companion(root), root.components().count(), root.clone()))
		.ok_or_else(|| CommonError::Invalid("the archive does not contain a Minecraft world (no level.dat)".into()))?;
	let companion = |suffix: &str| {
		let name = main.file_name()?.to_str()?;
		let root = main.with_file_name(format!("{name}{suffix}"));
		folders.iter().any(|path| path.starts_with(&root) && path != &root).then_some(root)
	};
	let roots = [Some(main.clone()), companion(COMPANION_SUFFIXES[0]), companion(COMPANION_SUFFIXES[1])];
	Ok(Layout { roots })
}

fn is_companion(root: &Path) -> bool {
	root.file_name().and_then(|name| name.to_str()).is_some_and(|name| companion_base(name).is_some())
}

fn extract<R: Read + Seek>(zip: &mut ZipArchive<R>, layout: &Layout, staging: &Path, mut progress: impl FnMut(f32)) -> Result<()> {
	let mut plan = Vec::new();
	let mut total = 0u64;
	for index in 0..zip.len() {
		let entry = zip.by_index(index).map_err(invalid)?;
		if entry.is_symlink() {
			continue;
		}
		let Some(path) = entry.enclosed_name() else { continue };
		let Some(target) = target(layout, &path, staging) else { continue };
		total += entry.size();
		plan.push((index, target));
	}
	let mut done = 0u64;
	let mut reported = 0.0;
	for (index, target) in plan {
		let mut entry = zip.by_index(index).map_err(invalid)?;
		if entry.is_dir() {
			std::fs::create_dir_all(&target)?;
			continue;
		}
		if let Some(parent) = target.parent() {
			std::fs::create_dir_all(parent)?;
		}
		std::io::copy(&mut entry, &mut File::create(&target)?)?;
		done += entry.size();
		let fraction = if total == 0 { 1.0 } else { done as f32 / total as f32 };
		if fraction - reported >= 0.01 {
			reported = fraction;
			progress(fraction);
		}
	}
	for (root, staged) in layout.roots.iter().zip(STAGED) {
		if root.is_some() {
			std::fs::create_dir_all(staging.join(staged))?;
		}
	}
	Ok(())
}

/// The longest matching root wins, so a world unpacked from the archive root still keeps its own folders.
fn target(layout: &Layout, path: &Path, staging: &Path) -> Option<PathBuf> {
	layout
		.roots
		.iter()
		.zip(STAGED)
		.filter_map(|(root, staged)| Some((root.as_ref()?, staged)))
		.filter(|(root, _)| path.starts_with(root))
		.max_by_key(|(root, _)| root.components().count())
		.and_then(|(root, staged)| {
			let relative = path.strip_prefix(root).ok()?;
			(!relative.as_os_str().is_empty()).then(|| staging.join(staged).join(relative))
		})
}

fn invalid(error: zip::result::ZipError) -> CommonError {
	CommonError::Invalid(format!("not a readable zip archive: {error}"))
}
