use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Component, Path, PathBuf};

use obsidian_common::unpack::{self, Limits, Unpacker, ZipName};
use obsidian_common::{ByteProgress, CommonError, Result, TaskHandle};
use zip::ZipArchive;

const METADATA_LIMIT: u64 = 4 << 20;
const PACK_FOLDERS: [&str; 12] = [
	"mods",
	"plugins",
	"config",
	"defaultconfigs",
	"kubejs",
	"scripts",
	"global_packs",
	"datapacks",
	"resourcepacks",
	"shaderpacks",
	"overrides",
	"server-overrides",
];
const LOADER_FOLDERS: [&str; 4] = ["libraries", "versions", ".fabric", ".quilt"];
/// The folder macOS adds beside the content when it zips a folder.
const MAC_METADATA: &str = "__MACOSX";

pub type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

pub fn open(bytes: &[u8]) -> Result<Archive<'_>> {
	open_reader(Cursor::new(bytes))
}

pub fn open_reader<R: Read + Seek>(reader: R) -> Result<ZipArchive<R>> {
	ZipArchive::new(reader).map_err(|error| CommonError::Invalid(format!("not a valid zip archive: {error}")))
}

pub fn open_file(path: &Path) -> Result<ZipArchive<BufReader<File>>> {
	open_reader(file_reader(path)?)
}

pub fn file_reader(path: &Path) -> Result<BufReader<File>> {
	Ok(BufReader::new(File::open(path)?))
}

pub fn read<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str, limit: u64) -> Option<Vec<u8>> {
	let mut entry = archive.by_name(name).ok()?;
	if entry.size() > limit {
		return None;
	}
	let mut buffer = Vec::with_capacity(entry.size() as usize);
	entry.read_to_end(&mut buffer).ok()?;
	Some(buffer)
}

pub fn read_text<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Option<String> {
	String::from_utf8(read(archive, name, METADATA_LIMIT)?).ok()
}

/// Zip reads block, so async callers hand them to the blocking pool.
pub async fn blocking<T: Send + 'static>(task: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
	tokio::task::spawn_blocking(task)
		.await
		.map_err(|error| CommonError::Other(error.to_string()))?
}

/// Runs an extraction on the blocking pool, reporting into `start..end` of the task's bar. Cancelling
/// the task stops it between chunks and removes what it wrote.
pub async fn on_task<T: Send + 'static>(
	task: &TaskHandle,
	start: f32,
	end: f32,
	work: impl FnOnce(ByteProgress<'_>) -> Result<T> + Send + 'static,
) -> Result<T> {
	let handle = task.clone();
	let before = task.allow_cancel(true);
	let outcome = task.shield(blocking(move || work(ByteProgress::new(&handle, 0).within(start, end)))).await;
	task.allow_cancel(before);
	outcome
}

pub fn extract_prefixes(
	source: impl Read + Seek,
	prefixes: &[String],
	directory: &Path,
	progress: Option<ByteProgress<'_>>,
) -> Result<()> {
	extract_prefixes_where(source, prefixes, directory, progress, |_| true)
}

/// Later prefixes win, so `server-overrides` replaces what `overrides` wrote.
pub fn extract_prefixes_where(
	source: impl Read + Seek,
	prefixes: &[String],
	directory: &Path,
	progress: Option<ByteProgress<'_>>,
	keep: impl Fn(&str) -> bool,
) -> Result<()> {
	let mut archive = open_reader(source)?;
	let names = unpack::zip_names(&mut archive)?;
	let mut picks = Vec::new();
	for prefix in prefixes {
		for entry in &names {
			let Ok(relative) = entry.name.strip_prefix(prefix) else {
				continue;
			};
			if !relative.as_os_str().is_empty() && keep(&pack_path(relative)) {
				picks.push((entry.index, directory.join(relative)));
			}
		}
	}
	write(&mut archive, &picks, directory, progress)?;
	Ok(())
}

/// The one folder a zip keeps everything in, as a prefix ending in a slash. Empty when the files sit at the top, or
/// when that folder is itself part of a server, such as `mods`.
pub fn wrapper<R: Read + Seek>(archive: &ZipArchive<R>) -> String {
	let mut roots = BTreeSet::new();
	for name in archive.file_names().filter_map(|name| name.ok()) {
		match name.split_once('/') {
			Some((MAC_METADATA, _)) => {}
			Some((root, _)) => drop(roots.insert(root.to_owned())),
			None => return String::new(),
		}
	}
	match (roots.pop_first(), roots.is_empty()) {
		(Some(root), true) if !PACK_FOLDERS.contains(&root.as_str()) && !LOADER_FOLDERS.contains(&root.as_str()) => root + "/",
		_ => String::new(),
	}
}

/// Entries inside the zip's wrapper folder, each with its path below that folder.
fn unwrapped<'a>(names: &'a [ZipName], wrapper: &str) -> impl Iterator<Item = (&'a ZipName, &'a Path)> {
	let root = PathBuf::from(wrapper);
	names.iter().filter_map(move |entry| {
		let relative = entry.name.strip_prefix(&root).ok()?;
		let metadata = wrapper.is_empty() && relative.starts_with(MAC_METADATA);
		(!relative.as_os_str().is_empty() && !metadata).then_some((entry, relative))
	})
}

/// A server pack's files, returned as the paths written. The mod loader's own files are left out, because the panel
/// installs the loader itself, unless the pack is `complete` and starts through a launcher of its own.
pub fn extract_server_pack(
	source: impl Read + Seek,
	directory: &Path,
	complete: bool,
	progress: Option<ByteProgress<'_>>,
) -> Result<Vec<String>> {
	let mut archive = open_reader(source)?;
	let root = wrapper(&archive);
	let names = unpack::zip_names(&mut archive)?;
	let mut picks = Vec::new();
	let mut written = Vec::new();
	for (entry, relative) in unwrapped(&names, &root) {
		if !complete && is_loader_artifact(relative) {
			continue;
		}
		picks.push((entry.index, directory.join(relative)));
		if !entry.is_dir {
			written.push(pack_path(relative));
		}
	}
	write(&mut archive, &picks, directory, progress)?;
	Ok(written)
}

/// Everything in the zip, with the folder that wraps it all left out, so the server's files land in `directory`.
pub fn extract_all(source: impl Read + Seek, directory: &Path, progress: Option<ByteProgress<'_>>) -> Result<()> {
	let mut archive = open_reader(source)?;
	let root = wrapper(&archive);
	let names = unpack::zip_names(&mut archive)?;
	let picks: Vec<_> = unwrapped(&names, &root).map(|(entry, relative)| (entry.index, directory.join(relative))).collect();
	write(&mut archive, &picks, directory, progress)?;
	Ok(())
}

pub fn override_folders(source: impl Read + Seek, prefixes: &[String]) -> Result<BTreeSet<String>> {
	let mut archive = open_reader(source)?;
	let names = unpack::zip_names(&mut archive)?;
	let mut folders = BTreeSet::new();
	for prefix in prefixes {
		for entry in &names {
			let Ok(relative) = entry.name.strip_prefix(prefix) else {
				continue;
			};
			let mut parts = relative.components();
			if let (Some(first), Some(_)) = (parts.next(), parts.next()) {
				folders.insert(first.as_os_str().to_string_lossy().into_owned());
			}
		}
	}
	Ok(folders)
}

fn write<R: Read + Seek>(
	archive: &mut ZipArchive<R>,
	picks: &[(usize, PathBuf)],
	directory: &Path,
	progress: Option<ByteProgress<'_>>,
) -> Result<usize> {
	let mut unpacker = Unpacker::new(directory, Limits::default())?;
	if let Some(progress) = progress {
		unpacker = unpacker.reporting(progress);
	}
	unpack::unpack_zip(archive, picks, unpacker)
}

fn is_loader_artifact(relative: &Path) -> bool {
	let parts: Vec<String> = relative
		.components()
		.map(|component| component.as_os_str().to_string_lossy().into_owned())
		.collect();
	match parts.as_slice() {
		[first, ..] if LOADER_FOLDERS.contains(&first.as_str()) => true,
		[name] => name.ends_with(".jar") || matches!(name.as_str(), "manifest.json" | "modlist.html"),
		_ => false,
	}
}

fn pack_path(path: &Path) -> String {
	path.components()
		.filter_map(|component| match component {
			Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
			_ => None,
		})
		.collect::<Vec<_>>()
		.join("/")
}
