use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bytesize::ByteSize;
use flate2::read::GzDecoder;
use zip::ZipArchive;

use crate::disk::{DiskSpace, no_space, reserve, space};
use crate::quota::{self, Room};
use crate::progress::ByteProgress;
use crate::{CommonError, Result, Unfinished};

pub const MAX_ENTRIES: usize = 250_000;
pub const MAX_BYTES: u64 = 64 << 30;
const BUFFER: usize = 64 << 10;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
	pub max_entries: usize,
	pub max_bytes: u64,
	/// Free space to leave. `None` keeps back what the disk needs to keep servers running, see [`reserve`].
	pub reserve: Option<u64>,
}

impl Default for Limits {
	fn default() -> Self {
		Self { max_entries: MAX_ENTRIES, max_bytes: MAX_BYTES, reserve: None }
	}
}

/// Writes archive entries within entry, size and disk limits. Every entry is written beside its target
/// and renamed into place, so a cut-off entry never replaces a file. Dropping it unfinished removes
/// the files and folders it created.
pub struct Unpacker<'a> {
	limits: Limits,
	space: Option<DiskSpace>,
	quota: Option<Room>,
	entries: usize,
	written: u64,
	progress: Option<ByteProgress<'a>>,
	created_files: Vec<PathBuf>,
	created_dirs: Vec<PathBuf>,
	finished: bool,
	buffer: Vec<u8>,
}

impl<'a> Unpacker<'a> {
	pub fn new(destination: &Path, limits: Limits) -> Result<Self> {
		Ok(Self {
			limits,
			space: space(destination).ok(),
			quota: quota::room(destination),
			entries: 0,
			written: 0,
			progress: None,
			created_files: Vec::new(),
			created_dirs: Vec::new(),
			finished: false,
			buffer: vec![0; BUFFER],
		})
	}

	/// Reports written bytes on a task and stops when it is cancelled.
	pub fn reporting(mut self, progress: ByteProgress<'a>) -> Self {
		self.progress = Some(progress);
		self
	}

	/// Checks the whole archive before anything is written.
	pub fn plan(&mut self, entries: usize, bytes: u64) -> Result<()> {
		if entries > self.limits.max_entries {
			return Err(too_many(self.limits.max_entries));
		}
		self.ensure_room(bytes)?;
		if let Some(progress) = &mut self.progress {
			progress.set_total(bytes);
		}
		Ok(())
	}

	pub fn dir(&mut self, target: &Path) -> Result<()> {
		self.count()?;
		self.make_dirs(target)
	}

	/// `declared` is the size the archive claims. An entry that turns out larger is refused.
	pub fn file(&mut self, reader: &mut impl Read, declared: u64, target: &Path, mode: Option<u32>) -> Result<()> {
		self.count()?;
		self.ensure_room(self.written.saturating_add(declared))?;
		if let Some(parent) = target.parent() {
			self.make_dirs(parent)?;
		}
		let existed = fs::symlink_metadata(target).is_ok();
		let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
		let part = Unfinished::new(part_path(target));
		let mut file = File::create(part.path())?;
		let mut copied = 0u64;
		loop {
			let read = reader.read(&mut self.buffer)?;
			if read == 0 {
				break;
			}
			copied += read as u64;
			if copied > declared {
				return Err(CommonError::Invalid(format!("archive entry {name} is larger than the archive says")));
			}
			file.write_all(&self.buffer[..read])?;
			self.written += read as u64;
			if let Some(progress) = &mut self.progress {
				progress.advance(read as u64, &name)?;
			}
		}
		drop(file);
		apply_mode(part.path(), mode)?;
		fs::rename(part.path(), target)?;
		part.keep();
		if !existed {
			self.created_files.push(target.to_path_buf());
		}
		Ok(())
	}

	/// Keeps what was written and returns the number of entries.
	pub fn finish(mut self) -> usize {
		self.finished = true;
		if let Some(progress) = &mut self.progress {
			progress.finish("Extracted");
		}
		self.entries
	}

	fn count(&mut self) -> Result<()> {
		self.entries += 1;
		if self.entries > self.limits.max_entries {
			return Err(too_many(self.limits.max_entries));
		}
		Ok(())
	}

	fn ensure_room(&self, total: u64) -> Result<()> {
		if total > self.limits.max_bytes {
			return Err(CommonError::Invalid(format!(
				"the archive unpacks to more than {}, the most one extraction may write",
				ByteSize(self.limits.max_bytes)
			)));
		}
		if let Some(quota) = &self.quota {
			quota.check(total, "unpacking this archive")?;
		}
		if let Some(space) = self.space {
			let floor = self.limits.reserve.unwrap_or_else(|| reserve(space.total));
			if total.saturating_add(floor) > space.available {
				return Err(no_space("unpacking this archive", total, space.available, floor));
			}
		}
		Ok(())
	}

	fn make_dirs(&mut self, dir: &Path) -> Result<()> {
		let mut missing = Vec::new();
		let mut probe = Some(dir);
		while let Some(path) = probe.filter(|path| fs::symlink_metadata(path).is_err()) {
			missing.push(path.to_path_buf());
			probe = path.parent();
		}
		if missing.is_empty() {
			return Ok(());
		}
		fs::create_dir_all(dir)?;
		self.created_dirs.extend(missing.into_iter().rev());
		Ok(())
	}
}

impl Drop for Unpacker<'_> {
	fn drop(&mut self) {
		if self.finished {
			return;
		}
		for file in self.created_files.iter().rev() {
			let _ = fs::remove_file(file);
		}
		for dir in self.created_dirs.iter().rev() {
			let _ = fs::remove_dir(dir);
		}
	}
}

#[derive(Debug, Clone)]
pub struct ZipName {
	pub index: usize,
	pub name: PathBuf,
	pub is_dir: bool,
}

/// Entries with a safe relative name, in archive order. Symlinks are left out, so an archive cannot
/// plant a link that later writes follow.
pub fn zip_names<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Vec<ZipName>> {
	let mut names = Vec::with_capacity(archive.len());
	for index in 0..archive.len() {
		let entry = archive.by_index_raw(index).map_err(corrupt)?;
		if entry.is_symlink() {
			continue;
		}
		if let Some(name) = entry.enclosed_name().filter(|name| !name.as_os_str().is_empty()) {
			names.push(ZipName { index, name, is_dir: entry.is_dir() });
		}
	}
	Ok(names)
}

/// Writes each picked entry to its target in the order given, after checking the whole set against
/// the limits. Returns the number of entries written.
pub fn unpack_zip<R: Read + Seek>(archive: &mut ZipArchive<R>, picks: &[(usize, PathBuf)], mut unpacker: Unpacker<'_>) -> Result<usize> {
	let mut bytes = 0u64;
	for (index, _) in picks {
		let entry = archive.by_index_raw(*index).map_err(corrupt)?;
		if !entry.is_dir() {
			bytes = bytes.saturating_add(entry.size());
		}
	}
	unpacker.plan(picks.len(), bytes)?;
	for (index, target) in picks {
		let mut entry = archive.by_index(*index).map_err(corrupt)?;
		if entry.is_dir() {
			unpacker.dir(target)?;
		} else {
			let (size, mode) = (entry.size(), entry.unix_mode());
			unpacker.file(&mut entry, size, target, mode)?;
		}
	}
	Ok(unpacker.finish())
}

/// Writes the files and folders of a `.tar.gz` to where `target` maps their names. Other entry types,
/// such as links and devices, are skipped. The archive is read twice: once to check the limits, then
/// to write.
pub fn unpack_tar_gz(archive: &Path, mut target: impl FnMut(&Path) -> Result<PathBuf>, mut unpacker: Unpacker<'_>) -> Result<usize> {
	let mut planned = Vec::new();
	let mut bytes = 0u64;
	for (position, entry) in open_tar_gz(archive)?.entries()?.enumerate() {
		let entry = entry?;
		let kind = entry.header().entry_type();
		if !(kind.is_file() || kind.is_dir()) {
			continue;
		}
		if planned.len() >= unpacker.limits.max_entries {
			return Err(too_many(unpacker.limits.max_entries));
		}
		let size = if kind.is_dir() { 0 } else { entry.size() };
		bytes = bytes.saturating_add(size);
		planned.push((position, target(&entry.path()?)?, kind.is_dir(), size, entry.header().mode().ok()));
	}
	unpacker.plan(planned.len(), bytes)?;
	let mut planned = planned.into_iter().peekable();
	for (position, entry) in open_tar_gz(archive)?.entries()?.enumerate() {
		let mut entry = entry?;
		let Some((_, target, is_dir, size, mode)) = planned.next_if(|item| item.0 == position) else {
			continue;
		};
		if is_dir {
			unpacker.dir(&target)?;
		} else {
			unpacker.file(&mut entry, size, &target, mode)?;
		}
	}
	if planned.next().is_some() {
		return Err(CommonError::Invalid("the archive changed while it was being extracted".into()));
	}
	Ok(unpacker.finish())
}

fn open_tar_gz(archive: &Path) -> Result<tar::Archive<GzDecoder<BufReader<File>>>> {
	Ok(tar::Archive::new(GzDecoder::new(BufReader::new(File::open(archive)?))))
}

fn corrupt(error: zip::result::ZipError) -> CommonError {
	CommonError::Invalid(format!("corrupt archive entry: {error}"))
}

fn too_many(limit: usize) -> CommonError {
	CommonError::Invalid(format!("the archive has more than {limit} entries"))
}

/// Unique per write, so two extractions into one folder never share a part file.
fn part_path(target: &Path) -> PathBuf {
	static NEXT: AtomicU64 = AtomicU64::new(0);
	let mut name = std::ffi::OsString::from(".");
	name.push(target.file_name().unwrap_or_default());
	name.push(format!(".{}-{}.unpacking", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
	target.with_file_name(name)
}

#[cfg(unix)]
fn apply_mode(path: &Path, mode: Option<u32>) -> Result<()> {
	use std::os::unix::fs::PermissionsExt;
	if let Some(mode) = mode {
		fs::set_permissions(path, fs::Permissions::from_mode((mode & 0o777) | 0o600))?;
	}
	Ok(())
}

#[cfg(not(unix))]
fn apply_mode(_path: &Path, _mode: Option<u32>) -> Result<()> {
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{EventBus, TaskRegistry};

	fn unpacker(dir: &Path) -> Unpacker<'static> {
		Unpacker::new(dir, Limits { reserve: Some(0), ..Limits::default() }).unwrap()
	}

	#[test]
	fn writes_files_and_folders() {
		let dir = tempfile::tempdir().unwrap();
		let mut unpacker = unpacker(dir.path());
		unpacker.dir(&dir.path().join("empty")).unwrap();
		unpacker.file(&mut &b"hello"[..], 5, &dir.path().join("a/b/c.txt"), None).unwrap();
		assert_eq!(unpacker.finish(), 2);
		assert_eq!(fs::read(dir.path().join("a/b/c.txt")).unwrap(), b"hello");
		assert!(dir.path().join("empty").is_dir());
		assert_eq!(fs::read_dir(dir.path().join("a/b")).unwrap().count(), 1);
	}

	#[test]
	fn an_unfinished_extraction_removes_only_what_it_created() {
		let dir = tempfile::tempdir().unwrap();
		fs::write(dir.path().join("kept.txt"), b"old").unwrap();
		let mut unpacker = unpacker(dir.path());
		unpacker.file(&mut &b"new"[..], 3, &dir.path().join("kept.txt"), None).unwrap();
		unpacker.file(&mut &b"x"[..], 1, &dir.path().join("deep/new.txt"), None).unwrap();
		drop(unpacker);
		assert_eq!(fs::read(dir.path().join("kept.txt")).unwrap(), b"new");
		assert!(!dir.path().join("deep").exists());
	}

	#[test]
	fn refuses_an_entry_larger_than_declared() {
		let dir = tempfile::tempdir().unwrap();
		let target = dir.path().join("big.bin");
		let mut unpacker = unpacker(dir.path());
		let error = unpacker.file(&mut &[0u8; 10][..], 4, &target, None).unwrap_err();
		assert!(matches!(error, CommonError::Invalid(_)));
		assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
	}

	#[test]
	fn plan_enforces_the_limits() {
		let dir = tempfile::tempdir().unwrap();
		let limits = Limits { max_entries: 2, max_bytes: 100, reserve: Some(0) };
		let mut unpacker = Unpacker::new(dir.path(), limits).unwrap();
		assert!(matches!(unpacker.plan(3, 1), Err(CommonError::Invalid(_))));
		assert!(matches!(unpacker.plan(1, 101), Err(CommonError::Invalid(_))));
		assert!(unpacker.plan(2, 100).is_ok());
		let mut starved = Unpacker::new(dir.path(), Limits { reserve: Some(u64::MAX / 2), ..Limits::default() }).unwrap();
		assert!(matches!(starved.plan(1, 1), Err(CommonError::InsufficientStorage(_))));
	}

	#[test]
	fn stops_when_the_task_is_cancelled() {
		let dir = tempfile::tempdir().unwrap();
		let registry = TaskRegistry::new(EventBus::new());
		let task = registry.create("test", "test", None);
		let mut unpacker = unpacker(dir.path()).reporting(ByteProgress::new(&task, 1));
		task.cancel();
		let error = unpacker.file(&mut &b"data"[..], 4, &dir.path().join("f"), None).unwrap_err();
		assert!(matches!(error, CommonError::Cancelled));
		drop(unpacker);
		assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
	}

	#[test]
	fn unpacks_safe_zip_entries_and_skips_the_rest() {
		use std::io::Cursor;
		use zip::write::SimpleFileOptions;
		let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
		let options = SimpleFileOptions::default();
		writer.add_directory("config/", options).unwrap();
		writer.start_file("config/a.toml", options).unwrap();
		writer.write_all(b"a = 1").unwrap();
		writer.start_file("../escape.txt", options).unwrap();
		writer.write_all(b"no").unwrap();
		writer.add_symlink("link", "/etc/passwd", options).unwrap();
		let bytes = writer.finish().unwrap().into_inner();

		let dir = tempfile::tempdir().unwrap();
		let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
		let names = zip_names(&mut archive).unwrap();
		let listed: Vec<_> = names.iter().map(|entry| entry.name.to_string_lossy().replace('\\', "/")).collect();
		assert_eq!(listed, ["config", "config/a.toml"]);
		let picks: Vec<_> = names.into_iter().map(|entry| (entry.index, dir.path().join(entry.name))).collect();
		assert_eq!(unpack_zip(&mut archive, &picks, unpacker(dir.path())).unwrap(), 2);
		assert_eq!(fs::read(dir.path().join("config/a.toml")).unwrap(), b"a = 1");
		assert!(!dir.path().join("link").exists());
	}

	#[test]
	fn unpacks_files_and_folders_of_a_tar_gz() {
		let dir = tempfile::tempdir().unwrap();
		let archive = dir.path().join("pack.tar.gz");
		let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(File::create(&archive).unwrap(), flate2::Compression::fast()));
		let mut header = tar::Header::new_gnu();
		header.set_size(5);
		header.set_mode(0o644);
		builder.append_data(&mut header, "world/level.dat", &b"level"[..]).unwrap();
		let mut link = tar::Header::new_gnu();
		link.set_entry_type(tar::EntryType::Symlink);
		link.set_size(0);
		builder.append_link(&mut link, "escape", "/etc").unwrap();
		builder.into_inner().unwrap().finish().unwrap();

		let out = dir.path().join("out");
		fs::create_dir(&out).unwrap();
		let written = unpack_tar_gz(&archive, |name| Ok(out.join(name)), unpacker(&out)).unwrap();
		assert_eq!(written, 1);
		assert_eq!(fs::read(out.join("world/level.dat")).unwrap(), b"level");
		assert!(fs::symlink_metadata(out.join("escape")).is_err());
	}

	#[cfg(unix)]
	#[test]
	fn keeps_the_executable_bit() {
		use std::os::unix::fs::PermissionsExt;
		let dir = tempfile::tempdir().unwrap();
		let target = dir.path().join("start.sh");
		let mut unpacker = unpacker(dir.path());
		unpacker.file(&mut &b"#!/bin/sh"[..], 9, &target, Some(0o100755)).unwrap();
		unpacker.finish();
		assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o755);
	}
}
