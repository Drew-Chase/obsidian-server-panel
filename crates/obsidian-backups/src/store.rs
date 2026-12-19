use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use chrono::{DateTime, NaiveDateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result, TaskHandle};
use obsidian_db::Db;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard, OwnedRwLockReadGuard, RwLock as AsyncRwLock};
use tokio::task::spawn_blocking;

use crate::chunks::ChunkStore;
use crate::manifest;
use crate::model::{BackupPolicy, OverLimit, PruneReport, RetentionPolicy, SnapshotInfo, StoreStats, TreeEntry};
use crate::safe_restore::{self, Files, SAFETY_LABEL};
use crate::{archive, index, relocate, restore, retention, snapshot};

mod archived;
mod offsite;
mod offsite_pull;
mod quota;
mod templates;

pub(crate) use templates::TEMPLATES_DIR;

pub(crate) const CHUNKS_DIR: &str = "chunks";
pub(crate) const SNAPSHOTS_DIR: &str = "snapshots";
const SAFETY_SNAPSHOTS_KEPT: usize = 3;
pub(crate) const SNAPSHOT_STAMP: &str = "%Y%m%d%H%M%S";

#[derive(Clone)]
pub struct BackupStore {
	root: Arc<AsyncRwLock<PathBuf>>,
	// A copy of `root` that can be read while a relocation holds `root` for writing.
	location: Arc<Mutex<PathBuf>>,
	relocating: Arc<AtomicBool>,
	db: Db,
	locks: Arc<Mutex<HashMap<InstanceId, Locks>>>,
	damaged: Arc<Mutex<HashMap<InstanceId, Vec<SnapshotInfo>>>>,
	archives: Arc<Mutex<HashMap<String, Arc<RwLock<()>>>>>,
	templates: Arc<RwLock<()>>,
	offsite: offsite::Slot,
}

#[derive(Clone, Default)]
struct Locks {
	files: Arc<RwLock<()>>,
	operations: Arc<AsyncMutex<()>>,
}

// Snapshots and restores hold `lock` for reading and sweeps hold it for writing, so a sweep never
// deletes a chunk that an in-flight snapshot is about to reference.
struct Repo {
	dir: PathBuf,
	chunks: ChunkStore,
	snapshots: PathBuf,
	lock: Arc<RwLock<()>>,
	_root: OwnedRwLockReadGuard<PathBuf>,
}

impl Repo {
	fn files<'a>(&'a self, target: &'a Path) -> Files<'a> {
		Files { dir: &self.dir, snapshots: &self.snapshots, chunks: &self.chunks, target }
	}
}

impl BackupStore {
	pub async fn open(root: impl Into<PathBuf>, db: Db) -> Result<Self> {
		let root = root.into();
		tokio::fs::create_dir_all(&root).await?;
		let store = Self {
			root: Arc::new(AsyncRwLock::new(root.clone())),
			location: Arc::new(Mutex::new(root.clone())),
			relocating: Arc::default(),
			db,
			locks: Arc::default(),
			damaged: Arc::default(),
			archives: Arc::default(),
			templates: Arc::default(),
			offsite: offsite::Slot::default(),
		};
		let pending = root.clone();
		blocking(move || offsite::clear_pending_pulls(&pending)).await?;
		store.reconcile(&root).await?;
		Ok(store)
	}

	pub async fn exclusive(&self, instance: InstanceId) -> OwnedMutexGuard<()> {
		self.locks(instance).operations.lock_owned().await
	}

	pub fn try_exclusive(&self, instance: InstanceId) -> Result<OwnedMutexGuard<()>> {
		self.locks(instance)
			.operations
			.try_lock_owned()
			.map_err(|_| CommonError::Conflict("a backup or restore of this server is running".into()))
	}

	/// Takes a snapshot of `source`. `over_limit` decides what happens when it would not fit within the backup limits.
	pub async fn snapshot(
		&self,
		instance: InstanceId,
		source: PathBuf,
		label: &str,
		over_limit: OverLimit,
		task: &TaskHandle,
	) -> Result<SnapshotInfo> {
		self.make_room(instance, over_limit, None).await?;
		let (policy_id, policy) = index::load_policy(self.db.pool(), instance).await?;
		let repo = self.repo(instance).await;
		let id = new_snapshot_id();
		let label = label.to_owned();
		let task = task.clone();
		let built = blocking(move || {
			let _guard = read_guard(&repo.lock);
			let built = snapshot::build(&source, &repo.chunks, policy.excludes, id, &label, &task)?;
			manifest::write(&repo.snapshots, &built)?;
			Ok(built)
		})
		.await?;
		let info = built.info();
		index::insert(self.db.pool(), instance, &info, policy_id).await?;
		if let Err(error) = self.make_room(instance, over_limit, Some(&info.id)).await {
			if let Err(cleanup) = self.delete(instance, &info.id).await {
				tracing::warn!(%cleanup, instance, snapshot = %info.id, "could not remove a backup that went over the limits");
			}
			return Err(error);
		}
		Ok(info)
	}

	/// Locked snapshots cannot be deleted, by hand, by retention or to stay within the limits.
	pub async fn set_locked(&self, instance: InstanceId, id: &str, locked: bool) -> Result<SnapshotInfo> {
		manifest::check_id(id)?;
		let mut info = index::find(self.db.pool(), instance, id).await?;
		let repo = self.repo(instance).await;
		let owned = id.to_owned();
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			manifest::set_locked(&repo.snapshots, &owned, locked)
		})
		.await?;
		index::set_locked(self.db.pool(), instance, id, locked).await?;
		info.locked = locked;
		Ok(info)
	}

	pub async fn list(&self, instance: InstanceId) -> Result<Vec<SnapshotInfo>> {
		let mut snapshots = index::list(self.db.pool(), instance).await?;
		snapshots.extend(self.damaged().get(&instance).into_iter().flatten().cloned());
		snapshots.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
		Ok(snapshots)
	}

	pub async fn get(&self, instance: InstanceId, id: &str) -> Result<SnapshotInfo> {
		index::find(self.db.pool(), instance, id).await
	}

	pub async fn tree(&self, instance: InstanceId, id: &str, path: &str) -> Result<Vec<TreeEntry>> {
		manifest::check_id(id)?;
		let repo = self.repo(instance).await;
		let id = id.to_owned();
		let path = path.to_owned();
		blocking(move || {
			let built = manifest::read(&repo.snapshots, &id)?;
			Ok(restore::children(&built, &path))
		})
		.await
	}

	pub async fn restore(
		&self,
		instance: InstanceId,
		id: &str,
		target: PathBuf,
		subpath: Option<String>,
		task: &TaskHandle,
	) -> Result<()> {
		manifest::check_id(id)?;
		let repo = self.repo(instance).await;
		let id = id.to_owned();
		let task = task.clone();
		let (safety, outcome) = blocking(move || {
			let _guard = read_guard(&repo.lock);
			repo.files(&target).restore(&id, subpath, new_snapshot_id(), &task)
		})
		.await?;
		index::insert(self.db.pool(), instance, &safety, None).await?;
		if let Err(error) = self.prune_safety_snapshots(instance).await {
			tracing::warn!(%error, instance, "could not remove old snapshots taken before restores");
		}
		outcome
	}

	/// Instances whose last restore was cut off, which leaves them with a mix of old and new files.
	pub async fn interrupted_restores(&self) -> Result<Vec<InstanceId>> {
		let root = self.root.read().await.clone();
		blocking(move || {
			let dirs = fs::read_dir(root)?.filter_map(|dir| dir.ok());
			Ok(dirs
				.filter(|dir| safe_restore::is_interrupted(&dir.path()))
				.filter_map(|dir| dir.file_name().to_str()?.parse().ok())
				.collect())
		})
		.await
	}

	/// Finishes the restore that was cut off, or puts the previous files back if that fails.
	pub async fn resume_restore(&self, instance: InstanceId, target: PathBuf, task: &TaskHandle) -> Result<()> {
		let repo = self.repo(instance).await;
		let task = task.clone();
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			repo.files(&target).resume(&task)
		})
		.await
	}

	async fn prune_safety_snapshots(&self, instance: InstanceId) -> Result<()> {
		let snapshots = index::list(self.db.pool(), instance).await?;
		let old = snapshots
			.iter()
			.filter(|snapshot| snapshot.label == SAFETY_LABEL)
			.skip(SAFETY_SNAPSHOTS_KEPT)
			.filter(|snapshot| !snapshot.locked);
		for snapshot in old {
			self.delete(instance, &snapshot.id).await?;
		}
		Ok(())
	}

	pub async fn export_zip<W>(&self, instance: InstanceId, id: &str, writer: W) -> Result<()>
	where
		W: Write + Send + 'static,
	{
		manifest::check_id(id)?;
		let repo = self.repo(instance).await;
		let id = id.to_owned();
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			let built = manifest::read(&repo.snapshots, &id)?;
			restore::export_zip(&built, &repo.chunks, writer)
		})
		.await
	}

	pub async fn delete(&self, instance: InstanceId, id: &str) -> Result<()> {
		manifest::check_id(id)?;
		let damaged = self.is_damaged(instance, id);
		if !damaged {
			index::find(self.db.pool(), instance, id).await?;
		}
		let repo = self.repo(instance).await;
		let owned = id.to_owned();
		blocking(move || {
			let _guard = write_guard(&repo.lock);
			// A damaged snapshot cannot be restored or unlocked, so its lock protects nothing.
			if !damaged && manifest::is_locked(&repo.snapshots, &owned) {
				return Err(CommonError::Conflict("this backup is locked. Unlock it before deleting it".into()));
			}
			manifest::remove(&repo.snapshots, &owned)?;
			sweep(&repo)?;
			Ok(())
		})
		.await?;
		if let Some(damaged) = self.damaged().get_mut(&instance) {
			damaged.retain(|snapshot| snapshot.id != id);
		}
		index::remove(self.db.pool(), instance, id).await
	}

	pub async fn prune(&self, instance: InstanceId, label: &str, keep: &RetentionPolicy) -> Result<PruneReport> {
		let mut snapshots = index::list(self.db.pool(), instance).await?;
		snapshots.retain(|snapshot| snapshot.label == label && !snapshot.locked);
		let expired = retention::expired(&snapshots, keep);
		if expired.is_empty() {
			return Ok(PruneReport::default());
		}
		let repo = self.repo(instance).await;
		let (removed, freed_bytes) = blocking(move || {
			let _guard = write_guard(&repo.lock);
			let mut removed = Vec::with_capacity(expired.len());
			for id in expired {
				if !manifest::is_locked(&repo.snapshots, &id) {
					manifest::remove(&repo.snapshots, &id)?;
					removed.push(id);
				}
			}
			let (_, freed) = sweep(&repo)?;
			Ok((removed, freed))
		})
		.await?;
		for id in &removed {
			index::remove(self.db.pool(), instance, id).await?;
		}
		Ok(PruneReport { removed, freed_bytes })
	}

	pub async fn stats(&self, instance: InstanceId) -> Result<StoreStats> {
		let totals = index::totals(self.db.pool(), instance).await?;
		let stored_bytes = self.stored_bytes(instance).await?;
		let dedup_ratio = if stored_bytes == 0 { 0.0 } else { totals.bytes as f64 / stored_bytes as f64 };
		Ok(StoreStats {
			snapshots: totals.count,
			locked: totals.locked,
			total_bytes: totals.bytes,
			stored_bytes,
			dedup_ratio,
		})
	}

	pub async fn policy(&self, instance: InstanceId) -> Result<BackupPolicy> {
		Ok(index::load_policy(self.db.pool(), instance).await?.1)
	}

	pub async fn set_policy(&self, instance: InstanceId, policy: &BackupPolicy) -> Result<()> {
		snapshot::excludes_matcher(Path::new("/"), &policy.excludes)?;
		index::save_policy(self.db.pool(), instance, policy).await
	}

	/// The folder chosen in the panel, if any. The environment and the default apply otherwise.
	pub async fn saved_location(db: &Db) -> Result<Option<PathBuf>> {
		index::load_location(db.pool()).await
	}

	pub fn instance_dir(&self, instance: InstanceId) -> PathBuf {
		self.location().join(instance.to_string())
	}

	pub fn location(&self) -> PathBuf {
		self.location.lock().unwrap_or_else(PoisonError::into_inner).clone()
	}

	pub fn is_relocating(&self) -> bool {
		self.relocating.load(Ordering::Acquire)
	}

	/// Creates `target` and checks it can take the backups, so a relocation fails before it starts a task.
	pub async fn check_location(&self, target: PathBuf, move_existing: bool) -> Result<PathBuf> {
		if self.is_relocating() {
			return Err(already_relocating());
		}
		let current = self.location();
		blocking(move || relocate::prepare(&current, &target, move_existing)).await
	}

	/// Points the store at `target`, after every running backup operation has finished. With `move_existing` the
	/// snapshots come along; otherwise they stay where they are and drop out of the panel until it points there again.
	/// `remember` saves the folder in the panel settings; without it the saved folder is cleared.
	pub async fn relocate(&self, target: PathBuf, move_existing: bool, remember: bool, task: &TaskHandle) -> Result<()> {
		if self.relocating.swap(true, Ordering::AcqRel) {
			return Err(already_relocating());
		}
		let outcome = self.switch_root(target, move_existing, remember, task).await;
		self.relocating.store(false, Ordering::Release);
		outcome
	}

	async fn switch_root(&self, target: PathBuf, move_existing: bool, remember: bool, task: &TaskHandle) -> Result<()> {
		let mut root = self.root.write().await;
		let current = root.clone();
		let checked = target.clone();
		let target = blocking(move || relocate::prepare(&current, &checked, move_existing)).await?;
		if move_existing {
			let (from, to, mover) = (root.clone(), target.clone(), task.clone());
			blocking(move || relocate::move_all(&from, &to, &mover)).await?;
			task.allow_cancel(false);
		}
		// The snapshots have already moved, so the store follows them even if the setting cannot be saved.
		let saved = index::save_location(self.db.pool(), remember.then_some(target.as_path())).await;
		if saved.is_ok()
			&& let Err(error) = self.db.flush().await
		{
			tracing::warn!(%error, "could not save the database after changing the backup folder");
		}
		*root = target.clone();
		*self.location.lock().unwrap_or_else(PoisonError::into_inner) = target.clone();
		self.damaged().clear();
		task.progress(1.0, "Indexing backups");
		self.reconcile(&target).await?;
		saved
	}

	async fn repo(&self, instance: InstanceId) -> Repo {
		let root = Arc::clone(&self.root).read_owned().await;
		let dir = root.join(instance.to_string());
		let lock = self.locks(instance).files;
		Repo { chunks: ChunkStore::new(dir.join(CHUNKS_DIR)), snapshots: dir.join(SNAPSHOTS_DIR), dir, lock, _root: root }
	}

	fn locks(&self, instance: InstanceId) -> Locks {
		self.locks.lock().unwrap_or_else(PoisonError::into_inner).entry(instance).or_default().clone()
	}

	fn damaged(&self) -> MutexGuard<'_, HashMap<InstanceId, Vec<SnapshotInfo>>> {
		self.damaged.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn is_damaged(&self, instance: InstanceId, id: &str) -> bool {
		self.damaged().get(&instance).is_some_and(|snapshots| snapshots.iter().any(|snapshot| snapshot.id == id))
	}

	async fn reconcile(&self, root: &Path) -> Result<()> {
		let live = index::live_instances(self.db.pool()).await?;
		let adopting = root.to_path_buf();
		blocking(move || archive::adopt_orphans(&adopting, &live)).await?;
		let indexed = index::indexed_ids(self.db.pool()).await?;
		let scanned = root.to_path_buf();
		let on_disk = blocking(move || disk_snapshots(&scanned)).await?;
		for (instance, id) in indexed.difference(&on_disk) {
			index::remove(self.db.pool(), *instance, id).await?;
		}
		let missing: Vec<(InstanceId, String)> = on_disk.difference(&indexed).cloned().collect();
		let reading = root.to_path_buf();
		let manifests = blocking(move || {
			Ok(missing
				.into_iter()
				.map(|(instance, id)| {
					let snapshots = reading.join(instance.to_string()).join(SNAPSHOTS_DIR);
					let read = manifest::read(&snapshots, &id);
					(instance, id, read)
				})
				.collect::<Vec<_>>())
		})
		.await?;
		for (instance, id, read) in manifests {
			let built = match read {
				Ok(built) => built,
				Err(error) => {
					tracing::error!(instance, snapshot = %id, %error, "backup manifest is damaged");
					self.damaged().entry(instance).or_default().push(damaged_info(id));
					continue;
				}
			};
			if let Err(error) = index::insert(self.db.pool(), instance, &built.info(), None).await {
				tracing::warn!(instance, %error, "could not re-index backup snapshot");
			}
		}
		let scanned = root.to_path_buf();
		let locked = blocking(move || Ok(disk_locks(&scanned))).await?;
		index::sync_locks(self.db.pool(), &locked).await
	}
}

fn disk_snapshots(root: &Path) -> Result<HashSet<(InstanceId, String)>> {
	let mut found = HashSet::new();
	for dir in fs::read_dir(root)? {
		let dir = dir?;
		let Some(instance) = dir.file_name().to_str().and_then(|name| name.parse::<InstanceId>().ok()) else {
			continue;
		};
		match manifest::list_ids(&dir.path().join(SNAPSHOTS_DIR)) {
			Ok(ids) => found.extend(ids.into_iter().map(|id| (instance, id))),
			Err(error) => tracing::error!(instance, %error, "backup folder cannot be read"),
		}
	}
	Ok(found)
}

fn disk_locks(root: &Path) -> HashSet<(InstanceId, String)> {
	let mut found = HashSet::new();
	for dir in relocate::instance_dirs(root).unwrap_or_default() {
		let Some(instance) = dir.file_name().and_then(|name| name.to_str()).and_then(|name| name.parse().ok()) else {
			continue;
		};
		match manifest::locked_ids(&dir.join(SNAPSHOTS_DIR)) {
			Ok(ids) => found.extend(ids.into_iter().map(|id| (instance, id))),
			Err(error) => tracing::error!(instance, %error, "backup locks cannot be read"),
		}
	}
	found
}

// Chunks a damaged manifest may still reference must survive, so nothing is swept until that snapshot is deleted.
fn sweep(repo: &Repo) -> Result<(u64, u64)> {
	sweep_chunks(&repo.chunks, &repo.snapshots)
}

fn sweep_chunks(chunks: &ChunkStore, snapshots: &Path) -> Result<(u64, u64)> {
	match manifest::referenced_chunks(snapshots) {
		Ok(referenced) => Ok(chunks.sweep(&referenced)?),
		Err(error) => {
			tracing::warn!(%error, "backup cleanup skipped because a manifest is damaged");
			Ok((0, 0))
		}
	}
}

pub(crate) async fn blocking<T, F>(work: F) -> Result<T>
where
	F: FnOnce() -> Result<T> + Send + 'static,
	T: Send + 'static,
{
	spawn_blocking(work).await.map_err(|error| CommonError::Other(error.to_string()))?
}

fn read_guard(lock: &RwLock<()>) -> RwLockReadGuard<'_, ()> {
	lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_guard(lock: &RwLock<()>) -> RwLockWriteGuard<'_, ()> {
	lock.write().unwrap_or_else(PoisonError::into_inner)
}

fn already_relocating() -> CommonError {
	CommonError::Conflict("the backup folder is already being changed".into())
}

fn new_snapshot_id() -> String {
	let now = Utc::now();
	format!("{}-{:08x}", now.format(SNAPSHOT_STAMP), now.timestamp_subsec_nanos())
}

pub(crate) fn damaged_info(id: String) -> SnapshotInfo {
	let created_at = id
		.split('-')
		.next()
		.and_then(|stamp| NaiveDateTime::parse_from_str(stamp, SNAPSHOT_STAMP).ok())
		.map_or(DateTime::UNIX_EPOCH, |stamp| stamp.and_utc());
	SnapshotInfo { id, label: "damaged".into(), file_count: 0, size_bytes: 0, created_at, damaged: true, locked: false }
}
