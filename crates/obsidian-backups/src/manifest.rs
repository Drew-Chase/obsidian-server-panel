use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, Result};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::locked;
use crate::model::SnapshotInfo;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
	pub id: String,
	pub label: String,
	pub created_at: DateTime<Utc>,
	pub file_count: u64,
	pub size_bytes: u64,
	#[serde(default)]
	pub excludes: Vec<String>,
	pub entries: Vec<Entry>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
	pub path: String,
	pub dir: bool,
	pub size: u64,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub chunks: Vec<String>,
}

impl Manifest {
	pub fn info(&self) -> SnapshotInfo {
		SnapshotInfo {
			id: self.id.clone(),
			label: self.label.clone(),
			file_count: self.file_count,
			size_bytes: self.size_bytes,
			created_at: self.created_at,
			damaged: false,
			locked: false,
		}
	}
}

const LOCK_EXTENSION: &str = "locked";
const PENDING_EXTENSION: &str = "pulling";

pub(crate) fn check_id(id: &str) -> Result<()> {
	if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
		Ok(())
	} else {
		Err(CommonError::Invalid(format!("invalid snapshot id `{id}`")))
	}
}

fn file_path(snapshots: &Path, id: &str) -> PathBuf {
	snapshots.join(format!("{id}.json"))
}

// The lock lives next to the manifest, so it survives a lost database and moves with the folder.
fn lock_path(snapshots: &Path, id: &str) -> PathBuf {
	snapshots.join(format!("{id}.{LOCK_EXTENSION}"))
}

pub(crate) fn file_len(snapshots: &Path, id: &str) -> u64 {
	fs::metadata(file_path(snapshots, id)).map_or(0, |metadata| metadata.len())
}

pub(crate) fn is_locked(snapshots: &Path, id: &str) -> bool {
	lock_path(snapshots, id).is_file()
}

pub(crate) fn set_locked(snapshots: &Path, id: &str, locked: bool) -> Result<()> {
	if !file_path(snapshots, id).is_file() {
		return Err(CommonError::NotFound(format!("snapshot {id}")));
	}
	if locked {
		File::create(lock_path(snapshots, id))?.sync_all()?;
		return Ok(());
	}
	remove_lock(snapshots, id)
}

fn remove_lock(snapshots: &Path, id: &str) -> Result<()> {
	match locked::retry(|| fs::remove_file(lock_path(snapshots, id))) {
		Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
		_ => Ok(()),
	}
}

pub(crate) fn locked_ids(snapshots: &Path) -> Result<HashSet<String>> {
	Ok(stems(snapshots, LOCK_EXTENSION)?.into_iter().collect())
}

pub(crate) fn read(snapshots: &Path, id: &str) -> Result<Manifest> {
	let file = match File::open(file_path(snapshots, id)) {
		Ok(file) => file,
		Err(error) if error.kind() == ErrorKind::NotFound => {
			return Err(CommonError::NotFound(format!("snapshot {id}")));
		}
		Err(error) => return Err(error.into()),
	};
	Ok(serde_json::from_reader(BufReader::new(file))?)
}

pub(crate) fn write(snapshots: &Path, manifest: &Manifest) -> Result<()> {
	write_to(snapshots, &file_path(snapshots, &manifest.id), manifest)
}

fn write_to(snapshots: &Path, path: &Path, manifest: &Manifest) -> Result<()> {
	fs::create_dir_all(snapshots)?;
	let mut temp = NamedTempFile::new_in(snapshots)?;
	{
		let mut out = BufWriter::new(temp.as_file_mut());
		serde_json::to_writer(&mut out, manifest)?;
		out.flush()?;
	}
	temp.as_file().sync_all()?;
	locked::persist(temp, path)?;
	Ok(())
}

// A snapshot being copied back from off-site storage. Its chunks count as referenced, so a cleanup that runs while they
// arrive keeps them, yet it is not a snapshot until `commit_pending` gives it its final name.
fn pending_path(snapshots: &Path, id: &str) -> PathBuf {
	snapshots.join(format!("{id}.{PENDING_EXTENSION}"))
}

pub(crate) fn write_pending(snapshots: &Path, manifest: &Manifest) -> Result<()> {
	write_to(snapshots, &pending_path(snapshots, &manifest.id), manifest)
}

pub(crate) fn commit_pending(snapshots: &Path, id: &str) -> Result<()> {
	Ok(locked::retry(|| fs::rename(pending_path(snapshots, id), file_path(snapshots, id)))?)
}

pub(crate) fn remove_pending(snapshots: &Path, id: &str) -> Result<()> {
	match locked::retry(|| fs::remove_file(pending_path(snapshots, id))) {
		Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
		_ => Ok(()),
	}
}

/// Drops copies from off-site storage that a stop of the panel cut off.
pub(crate) fn clear_pending(snapshots: &Path) -> Result<()> {
	for id in stems(snapshots, PENDING_EXTENSION)? {
		remove_pending(snapshots, &id)?;
	}
	Ok(())
}

pub(crate) fn remove(snapshots: &Path, id: &str) -> Result<()> {
	match locked::retry(|| fs::remove_file(file_path(snapshots, id))) {
		Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
		_ => {}
	}
	remove_lock(snapshots, id)
}

pub(crate) fn list_ids(snapshots: &Path) -> Result<Vec<String>> {
	stems(snapshots, "json")
}

fn stems(snapshots: &Path, extension: &str) -> Result<Vec<String>> {
	let entries = match fs::read_dir(snapshots) {
		Ok(entries) => entries,
		Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
		Err(error) => return Err(error.into()),
	};
	let mut ids = Vec::new();
	for entry in entries {
		let path = entry?.path();
		if path.extension().is_some_and(|ext| ext == extension)
			&& let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
		{
			ids.push(stem.to_owned());
		}
	}
	Ok(ids)
}

// An unreadable manifest aborts collection so a sweep never deletes chunks it may still reference.
pub(crate) fn referenced_chunks(snapshots: &Path) -> Result<HashSet<String>> {
	let mut hashes = HashSet::new();
	for id in list_ids(snapshots)? {
		let manifest = read(snapshots, &id)?;
		hashes.extend(manifest.entries.into_iter().flat_map(|entry| entry.chunks));
	}
	for id in stems(snapshots, PENDING_EXTENSION)? {
		let manifest: Manifest = serde_json::from_reader(BufReader::new(File::open(pending_path(snapshots, &id))?))?;
		hashes.extend(manifest.entries.into_iter().flat_map(|entry| entry.chunks));
	}
	Ok(hashes)
}
