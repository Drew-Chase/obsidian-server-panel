//! Backups of deleted servers. They move to `deleted/<instance>-<time>` so a new server never inherits them, and keep a
//! record of what the server was so a snapshot can become a new server.

use std::collections::HashSet;
use std::fs;
use std::io::{BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::chunks::dir_size;
use crate::model::{ArchivedServer, ServerRecord, SnapshotInfo};
use crate::store::{CHUNKS_DIR, SNAPSHOT_STAMP, SNAPSHOTS_DIR, damaged_info};
use crate::{locked, manifest, relocate};

pub(crate) const DELETED_DIR: &str = "deleted";
const RECORD_FILE: &str = "server.json";
const SUMMARY_FILE: &str = "archive.json";

#[derive(Serialize, Deserialize)]
struct Summary {
	deleted_at: DateTime<Utc>,
	snapshots: Vec<SnapshotInfo>,
	stored_bytes: u64,
}

pub(crate) fn check_key(key: &str) -> Result<InstanceId> {
	let invalid = || CommonError::Invalid(format!("invalid backup set `{key}`"));
	let (instance, stamp) = key.split_once('-').ok_or_else(invalid)?;
	if stamp.is_empty() || !stamp.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-') {
		return Err(invalid());
	}
	instance.parse().map_err(|_| invalid())
}

pub(crate) fn dir(root: &Path, key: &str) -> PathBuf {
	root.join(DELETED_DIR).join(key)
}

/// Moves the backups of a deleted server out of the way. Returns `None` when it had no snapshots, and removes whatever
/// was left of its folder then.
pub(crate) fn archive(root: &Path, instance: InstanceId, record: Option<&ServerRecord>) -> Result<Option<String>> {
	let source = root.join(instance.to_string());
	if !source.is_dir() {
		return Ok(None);
	}
	if manifest::list_ids(&source.join(SNAPSHOTS_DIR))?.is_empty() {
		remove_tree(&source)?;
		return Ok(None);
	}
	if let Some(record) = record {
		write_json(&source, RECORD_FILE, record)?;
	}
	let deleted = root.join(DELETED_DIR);
	fs::create_dir_all(&deleted)?;
	let now = Utc::now();
	let key = free_key(&deleted, &format!("{instance}-{}", now.format(SNAPSHOT_STAMP)));
	let target = deleted.join(&key);
	locked::retry(|| fs::rename(&source, &target))?;
	if let Err(error) = write_json(&target, SUMMARY_FILE, &summarize(&target, now)) {
		tracing::warn!(%error, key, "could not save the summary of a deleted server's backups");
	}
	Ok(Some(key))
}

/// Archives the backup folders of servers that no longer exist, such as those deleted before backups were kept.
pub(crate) fn adopt_orphans(root: &Path, live: &HashSet<InstanceId>) -> Result<()> {
	for dir in relocate::instance_dirs(root)? {
		let Some(instance) = dir.file_name().and_then(|name| name.to_str()).and_then(|name| name.parse().ok()) else {
			continue;
		};
		if live.contains(&instance) {
			continue;
		}
		match archive(root, instance, None) {
			Ok(Some(key)) => tracing::info!(instance, key, "kept the backups of a server that no longer exists"),
			Ok(None) => {}
			Err(error) => tracing::error!(instance, %error, "could not set aside the backups of a deleted server"),
		}
	}
	Ok(())
}

pub(crate) fn list(root: &Path) -> Result<Vec<ArchivedServer>> {
	let entries = match fs::read_dir(root.join(DELETED_DIR)) {
		Ok(entries) => entries,
		Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
		Err(error) => return Err(error.into()),
	};
	let mut found = Vec::new();
	for entry in entries {
		let entry = entry?;
		let Some(key) = entry.file_name().to_str().map(str::to_owned) else {
			continue;
		};
		if check_key(&key).is_err() || !entry.file_type()?.is_dir() {
			continue;
		}
		match load(root, &key) {
			Ok(archived) => found.push(archived),
			Err(error) => tracing::error!(key, %error, "could not read the backups of a deleted server"),
		}
	}
	found.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at).then_with(|| b.key.cmp(&a.key)));
	Ok(found)
}

pub(crate) fn load(root: &Path, key: &str) -> Result<ArchivedServer> {
	let instance_id = check_key(key)?;
	let dir = dir(root, key);
	if !dir.is_dir() {
		return Err(CommonError::NotFound(format!("backups of deleted server {key}")));
	}
	let summary = match read_json::<Summary>(&dir, SUMMARY_FILE) {
		Ok(Some(summary)) => summary,
		_ => {
			let summary = summarize(&dir, key_time(key));
			if let Err(error) = write_json(&dir, SUMMARY_FILE, &summary) {
				tracing::warn!(%error, key, "could not save the summary of a deleted server's backups");
			}
			summary
		}
	};
	let server = read_json::<ServerRecord>(&dir, RECORD_FILE).unwrap_or_else(|error| {
		tracing::warn!(%error, key, "the record of a deleted server cannot be read");
		None
	});
	Ok(ArchivedServer {
		key: key.to_owned(),
		instance_id,
		deleted_at: summary.deleted_at,
		server,
		snapshots: summary.snapshots,
		stored_bytes: summary.stored_bytes,
	})
}

pub(crate) fn remove(root: &Path, key: &str) -> Result<()> {
	check_key(key)?;
	let dir = dir(root, key);
	if !dir.is_dir() {
		return Err(CommonError::NotFound(format!("backups of deleted server {key}")));
	}
	remove_tree(&dir)?;
	let _ = fs::remove_dir(root.join(DELETED_DIR));
	Ok(())
}

pub(crate) fn remove_tree(dir: &Path) -> Result<()> {
	match locked::retry(|| fs::remove_dir_all(dir)) {
		Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
		_ => Ok(()),
	}
}

fn summarize(dir: &Path, deleted_at: DateTime<Utc>) -> Summary {
	let snapshots_dir = dir.join(SNAPSHOTS_DIR);
	let ids = manifest::list_ids(&snapshots_dir).unwrap_or_else(|error| {
		tracing::error!(%error, path = %dir.display(), "backup folder cannot be read");
		Vec::new()
	});
	let locked = manifest::locked_ids(&snapshots_dir).unwrap_or_default();
	let mut snapshots: Vec<SnapshotInfo> = ids
		.into_iter()
		.map(|id| {
			let mut info = match manifest::read(&snapshots_dir, &id) {
				Ok(built) => built.info(),
				Err(_) => damaged_info(id),
			};
			info.locked = locked.contains(&info.id);
			info
		})
		.collect();
	snapshots.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
	let stored_bytes = dir_size(&dir.join(CHUNKS_DIR)) + dir_size(&snapshots_dir);
	Summary { deleted_at, snapshots, stored_bytes }
}

fn free_key(deleted: &Path, base: &str) -> String {
	let mut key = base.to_owned();
	let mut attempt = 1;
	while deleted.join(&key).exists() {
		key = format!("{base}-{attempt}");
		attempt += 1;
	}
	key
}

fn key_time(key: &str) -> DateTime<Utc> {
	key.split('-')
		.nth(1)
		.and_then(|stamp| NaiveDateTime::parse_from_str(stamp, SNAPSHOT_STAMP).ok())
		.map_or(DateTime::UNIX_EPOCH, |stamp| stamp.and_utc())
}

fn read_json<T: DeserializeOwned>(dir: &Path, name: &str) -> Result<Option<T>> {
	match fs::File::open(dir.join(name)) {
		Ok(file) => Ok(Some(serde_json::from_reader(BufReader::new(file))?)),
		Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
		Err(error) => Err(error.into()),
	}
}

fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<()> {
	let mut temp = NamedTempFile::new_in(dir)?;
	temp.write_all(&serde_json::to_vec_pretty(value)?)?;
	temp.as_file().sync_all()?;
	Ok(locked::persist(temp, &dir.join(name))?)
}

#[cfg(test)]
mod tests {
	use obsidian_common::{EventBus, TaskRegistry};

	use super::*;
	use crate::chunks::ChunkStore;
	use crate::snapshot;

	fn snapshot_into(root: &Path, instance: InstanceId, id: &str) {
		let source = root.join("source");
		fs::create_dir_all(&source).unwrap();
		fs::write(source.join("level.dat"), id).unwrap();
		let dir = root.join(instance.to_string());
		let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
		let built = snapshot::build(&source, &ChunkStore::new(dir.join(CHUNKS_DIR)), Vec::new(), id.into(), "manual", &task)
			.unwrap();
		manifest::write(&dir.join(SNAPSHOTS_DIR), &built).unwrap();
	}

	#[test]
	fn keys_name_the_instance_and_refuse_paths() {
		assert_eq!(check_key("12-20261218103000").unwrap(), 12);
		assert_eq!(check_key("12-20261218103000-2").unwrap(), 12);
		for bad in ["12", "x-2026", "12-", "12-../../etc", "12-2026/1", "-2026"] {
			assert!(check_key(bad).is_err(), "{bad}");
		}
		assert_eq!(key_time("3-20260102030405").to_rfc3339(), "2026-01-02T03:04:05+00:00");
	}

	#[test]
	fn archiving_moves_snapshots_aside_with_the_record() -> Result<()> {
		let root = tempfile::tempdir()?;
		snapshot_into(root.path(), 4, "20260101000000-00000001");
		snapshot_into(root.path(), 4, "20260102000000-00000001");
		let record = ServerRecord { name: "Survival".into(), owner_id: Some(1), ..ServerRecord::default() };
		let key = archive(root.path(), 4, Some(&record))?.expect("archived");
		assert!(!root.path().join("4").exists(), "a new server 4 starts without these backups");
		let archived = load(root.path(), &key)?;
		assert_eq!(archived.instance_id, 4);
		assert_eq!(archived.server.expect("record").name, "Survival");
		assert_eq!(archived.snapshots.len(), 2);
		assert_eq!(archived.snapshots[0].id, "20260102000000-00000001");
		assert!(archived.stored_bytes > 0);

		snapshot_into(root.path(), 4, "20260103000000-00000001");
		let again = archive(root.path(), 4, None)?.expect("archived");
		assert_ne!(again, key);
		assert_eq!(list(root.path())?.len(), 2);

		remove(root.path(), &key)?;
		remove(root.path(), &again)?;
		assert!(list(root.path())?.is_empty());
		assert!(!root.path().join(DELETED_DIR).exists());
		Ok(())
	}

	#[test]
	fn orphans_are_adopted_and_empty_folders_removed() -> Result<()> {
		let root = tempfile::tempdir()?;
		snapshot_into(root.path(), 1, "20260101000000-00000001");
		snapshot_into(root.path(), 2, "20260101000000-00000001");
		fs::create_dir_all(root.path().join("3/chunks"))?;
		adopt_orphans(root.path(), &HashSet::from([1]))?;
		assert!(root.path().join("1").is_dir(), "live servers keep their backups");
		assert!(!root.path().join("2").exists());
		assert!(!root.path().join("3").exists(), "a folder without snapshots is removed");
		let archived = list(root.path())?;
		assert_eq!(archived.len(), 1);
		assert_eq!(archived[0].instance_id, 2);
		assert!(archived[0].server.is_none());

		fs::remove_file(dir(root.path(), &archived[0].key).join(SUMMARY_FILE))?;
		assert_eq!(load(root.path(), &archived[0].key)?.snapshots.len(), 1, "a lost summary is rebuilt");
		Ok(())
	}
}
