use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::{StreamExt, TryStreamExt, stream};
use obsidian_common::{CommonError, InstanceId, Result, TaskHandle};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use super::{BackupStore, SNAPSHOTS_DIR, blocking, read_guard};
use crate::index;
use crate::manifest::{self, Manifest};
use crate::model::{RetentionPolicy, SnapshotInfo};
use crate::offsite::target::{Offsite, Target};
use crate::offsite::{OffsiteCheck, OffsiteConfig, OffsiteListing, OffsiteSnapshot, OffsiteState, index as remote_index, layout};
use crate::{relocate, retention};

pub(super) const TRANSFERS: usize = 4;

#[derive(Clone, Default)]
pub(crate) struct Slot {
	current: Arc<Mutex<Option<Arc<Offsite>>>>,
	// One operation at a time per server folder, so a cleanup never removes chunks an upload has not referenced yet.
	folders: Arc<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
	synced: Arc<Mutex<HashSet<String>>>,
}

impl Slot {
	fn current(&self) -> MutexGuard<'_, Option<Arc<Offsite>>> {
		self.current.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn folder_lock(&self, folder: &str) -> Arc<AsyncMutex<()>> {
		let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
		Arc::clone(folders.entry(folder.to_owned()).or_default())
	}

	fn synced(&self) -> MutexGuard<'_, HashSet<String>> {
		self.synced.lock().unwrap_or_else(PoisonError::into_inner)
	}
}

pub(crate) struct Connection {
	pub target: Arc<Target>,
	pub folder: String,
	pub keep: RetentionPolicy,
	_guard: OwnedMutexGuard<()>,
}

impl BackupStore {
	/// Points off-site copies at `config`, or turns them off. The bucket is reached on first use.
	pub fn set_offsite(&self, config: Option<OffsiteConfig>) -> Result<()> {
		let offsite = config.map(|config| config.normalized().and_then(Offsite::new)).transpose()?;
		*self.offsite.current() = offsite.map(Arc::new);
		self.offsite.synced().clear();
		Ok(())
	}

	#[cfg(test)]
	pub(crate) fn set_offsite_objects(&self, config: OffsiteConfig, objects: Arc<dyn crate::offsite::objects::Objects>) {
		*self.offsite.current() = Some(Arc::new(Offsite::with_objects(config, objects)));
		self.offsite.synced().clear();
	}

	/// Checks that `config` can write, read and delete in its bucket, and that its passphrase opens what is there.
	pub async fn check_offsite(config: OffsiteConfig) -> Result<OffsiteCheck> {
		Offsite::new(config.normalized()?)?.check().await
	}

	pub fn offsite_state(&self) -> OffsiteState {
		match self.offsite.current().as_ref() {
			Some(offsite) => offsite.state(),
			None => OffsiteState { configured: false, connected: false, error: None },
		}
	}

	pub fn offsite_auto_upload(&self) -> bool {
		self.offsite.current().as_ref().is_some_and(|offsite| offsite.config.auto_upload)
	}

	fn configured_offsite(&self) -> Result<Arc<Offsite>> {
		self.offsite
			.current()
			.clone()
			.ok_or_else(|| CommonError::Conflict("off-site storage is not set up. An administrator can add it in Settings".into()))
	}

	pub(crate) async fn folder(&self, instance: InstanceId) -> Result<String> {
		Ok(layout::folder(instance, remote_index::created_at(self.db.pool(), instance).await?))
	}

	pub(crate) async fn connect_offsite(&self, instance: InstanceId) -> Result<Connection> {
		let offsite = self.configured_offsite()?;
		let target = offsite.target().await?;
		let folder = self.folder(instance).await?;
		let guard = self.offsite.folder_lock(&folder).lock_owned().await;
		Ok(Connection { target, folder, keep: offsite.config.retention(), _guard: guard })
	}

	/// The off-site copies of a server's backups. The bucket is checked once per start of the panel, or on `refresh`;
	/// otherwise the panel's index answers, so polling the list costs no requests.
	pub async fn offsite_list(&self, instance: InstanceId, refresh: bool) -> Result<OffsiteListing> {
		let Some(offsite) = self.offsite.current().clone() else {
			return Ok(OffsiteListing { configured: false, auto_upload: false, snapshots: Vec::new(), error: None });
		};
		let folder = self.folder(instance).await?;
		let mut error = None;
		if refresh || !self.offsite.synced().contains(&folder) {
			// A running transfer holds the folder and refreshes the index itself.
			if let Ok(guard) = self.offsite.folder_lock(&folder).try_lock_owned() {
				let synced = async {
					let target = offsite.target().await?;
					let connection = Connection { target, folder: folder.clone(), keep: offsite.config.retention(), _guard: guard };
					self.sync_offsite(instance, &connection).await
				};
				if let Err(failure) = synced.await {
					error = Some(failure.to_string());
				}
			}
		}
		let local = self.local_ids(instance).await?;
		let snapshots = remote_index::list(self.db.pool(), &folder, &local).await?;
		Ok(OffsiteListing { configured: true, auto_upload: offsite.config.auto_upload, snapshots, error })
	}

	async fn local_ids(&self, instance: InstanceId) -> Result<HashSet<String>> {
		Ok(index::list(self.db.pool(), instance).await?.into_iter().map(|snapshot| snapshot.id).collect())
	}

	/// Brings the index in line with the snapshots in the bucket.
	async fn sync_offsite(&self, instance: InstanceId, connection: &Connection) -> Result<()> {
		let pool = self.db.pool();
		let remote: HashSet<String> = connection.target.snapshot_ids(&connection.folder).await?.into_iter().collect();
		let indexed = remote_index::ids(pool, &connection.folder).await?;
		for gone in indexed.difference(&remote) {
			remote_index::remove(pool, &connection.folder, gone).await?;
		}
		for found in remote.difference(&indexed) {
			match connection.target.manifest(&connection.folder, found).await {
				Ok(built) => remote_index::insert(pool, instance, &connection.folder, &built.info()).await?,
				Err(error) => tracing::warn!(instance, snapshot = %found, %error, "off-site snapshot cannot be read"),
			}
		}
		self.offsite.synced().insert(connection.folder.clone());
		Ok(())
	}

	/// Copies a backup to off-site storage. Only chunks the bucket does not hold yet are sent, then retention runs there.
	pub async fn upload_offsite(&self, instance: InstanceId, id: &str, task: &TaskHandle) -> Result<OffsiteSnapshot> {
		manifest::check_id(id)?;
		let info = index::find(self.db.pool(), instance, id).await?;
		task.progress(0.0, "Connecting to off-site storage");
		let connection = self.connect_offsite(instance).await?;
		if !info.locked && self.outlived_offsite(instance, &connection, &info).await? {
			return Err(CommonError::Conflict(
				"off-site retention keeps only newer copies, so this one would be removed right away. Lock the backup to keep a copy off-site".into(),
			));
		}
		let built = self.local_manifest(instance, id).await?;
		task.progress(0.0, "Checking what is already off-site");
		let present: HashSet<String> = connection.target.chunk_names(&connection.folder).await?.into_iter().collect();
		let missing: Vec<String> = chunk_hashes(&built)
			.into_iter()
			.filter(|hash| !present.contains(&connection.target.vault.chunk_name(hash)))
			.collect();
		let total = missing.len();
		let done = AtomicUsize::new(0);
		let sending = stream::iter(missing).map(|hash| {
			let (connection, done) = (&connection, &done);
			async move {
				let packed = self.read_packed(instance, hash.clone()).await?;
				let sealed = connection.target.vault.seal(hash.as_bytes(), &packed)?;
				let key = connection.target.layout.chunk(&connection.folder, &connection.target.vault.chunk_name(&hash));
				connection.target.objects.put(&key, sealed).await?;
				let sent = done.fetch_add(1, Ordering::Relaxed) + 1;
				task.progress(sent as f32 / total.max(1) as f32, format!("Uploading {sent} of {total} new chunks"));
				Ok::<_, CommonError>(())
			}
		});
		task.cancellable(sending.buffer_unordered(TRANSFERS).try_collect::<()>()).await?;
		task.progress(1.0, "Saving the backup index off-site");
		connection.target.put_manifest(&connection.folder, &built).await?;
		remote_index::insert(self.db.pool(), instance, &connection.folder, &info).await?;
		if let Err(error) = self.apply_offsite_retention(instance, &connection).await {
			tracing::warn!(%error, instance, "off-site retention pass failed");
		}
		Ok(OffsiteSnapshot {
			id: info.id,
			label: info.label,
			file_count: info.file_count,
			size_bytes: info.size_bytes,
			created_at: info.created_at,
			uploaded_at: chrono::Utc::now(),
			local: true,
		})
	}

	/// Removes the off-site copy of a backup. A backup locked in the panel keeps its copy too.
	pub async fn delete_offsite(&self, instance: InstanceId, id: &str) -> Result<()> {
		manifest::check_id(id)?;
		if index::find(self.db.pool(), instance, id).await.is_ok_and(|snapshot| snapshot.locked) {
			return Err(CommonError::Conflict("this backup is locked. Unlock it before deleting its off-site copy".into()));
		}
		let connection = self.connect_offsite(instance).await?;
		connection.target.objects.delete(&connection.target.layout.snapshot(&connection.folder, id)).await?;
		remote_index::remove(self.db.pool(), &connection.folder, id).await?;
		self.sweep_offsite(instance, &connection).await
	}

	async fn retention_candidates(&self, instance: InstanceId, connection: &Connection) -> Result<Vec<SnapshotInfo>> {
		let locked: HashSet<String> =
			index::list(self.db.pool(), instance).await?.into_iter().filter(|s| s.locked).map(|s| s.id).collect();
		let remote = remote_index::list(self.db.pool(), &connection.folder, &HashSet::new()).await?;
		Ok(remote.iter().filter(|snapshot| !locked.contains(&snapshot.id)).map(OffsiteSnapshot::info).collect())
	}

	/// Whether off-site retention would remove a copy of `info` as soon as it arrived.
	async fn outlived_offsite(&self, instance: InstanceId, connection: &Connection, info: &SnapshotInfo) -> Result<bool> {
		if !self.offsite.synced().contains(&connection.folder) {
			self.sync_offsite(instance, connection).await?;
		}
		let mut candidates = self.retention_candidates(instance, connection).await?;
		if !candidates.iter().any(|snapshot| snapshot.id == info.id) {
			candidates.push(info.clone());
		}
		Ok(retention::expired(&candidates, &connection.keep).contains(&info.id))
	}

	async fn apply_offsite_retention(&self, instance: InstanceId, connection: &Connection) -> Result<()> {
		self.sync_offsite(instance, connection).await?;
		let candidates = self.retention_candidates(instance, connection).await?;
		let expired = retention::expired(&candidates, &connection.keep);
		if expired.is_empty() {
			return Ok(());
		}
		for id in &expired {
			connection.target.objects.delete(&connection.target.layout.snapshot(&connection.folder, id)).await?;
			remote_index::remove(self.db.pool(), &connection.folder, id).await?;
		}
		tracing::info!(instance, removed = expired.len(), "removed off-site backups past their retention");
		self.sweep_offsite(instance, connection).await
	}

	/// Removes chunks no off-site snapshot of the server references. A manifest that cannot be read stops the cleanup.
	async fn sweep_offsite(&self, instance: InstanceId, connection: &Connection) -> Result<()> {
		let target = &connection.target;
		let local = self.local_ids(instance).await?;
		let mut referenced = HashSet::new();
		for id in target.snapshot_ids(&connection.folder).await? {
			let built = match local.contains(&id) {
				true => self.local_manifest(instance, &id).await?,
				false => target.manifest(&connection.folder, &id).await?,
			};
			referenced.extend(chunk_hashes(&built).iter().map(|hash| target.vault.chunk_name(hash)));
		}
		let unused: Vec<String> =
			target.chunk_names(&connection.folder).await?.into_iter().filter(|name| !referenced.contains(name)).collect();
		stream::iter(unused)
			.map(|name| async move { target.objects.delete(&target.layout.chunk(&connection.folder, &name)).await })
			.buffer_unordered(TRANSFERS)
			.try_collect::<()>()
			.await
	}

	/// Removes the off-site copies of a deleted server, in the background, when its backups are discarded.
	pub(crate) fn purge_offsite_later(&self, instance: InstanceId) {
		let store = self.clone();
		tokio::spawn(async move {
			if let Err(error) = store.purge_offsite(instance).await {
				tracing::warn!(%error, instance, "could not remove the off-site copies of a deleted server's backups");
			}
		});
	}

	async fn purge_offsite(&self, instance: InstanceId) -> Result<()> {
		let folders = remote_index::folders_of(self.db.pool(), instance).await?;
		if folders.is_empty() {
			return Ok(());
		}
		let target = self.configured_offsite()?.target().await?;
		let target = &target;
		for folder in folders {
			let _guard = self.offsite.folder_lock(&folder).lock_owned().await;
			let keys = target.objects.list(&target.layout.server(&folder)).await?;
			stream::iter(keys).map(|key| async move { target.objects.delete(&key).await }).buffer_unordered(TRANSFERS).try_collect::<()>().await?;
			remote_index::remove_folder(self.db.pool(), &folder).await?;
		}
		Ok(())
	}

	pub(crate) async fn local_manifest(&self, instance: InstanceId, id: &str) -> Result<Manifest> {
		let repo = self.repo(instance).await;
		let id = id.to_owned();
		blocking(move || manifest::read(&repo.snapshots, &id)).await
	}

	async fn read_packed(&self, instance: InstanceId, hash: String) -> Result<Vec<u8>> {
		let repo = self.repo(instance).await;
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			repo.chunks.read_packed(&hash)
		})
		.await
	}
}

pub(crate) fn chunk_hashes(built: &Manifest) -> BTreeSet<String> {
	built.entries.iter().flat_map(|entry| entry.chunks.iter().cloned()).collect()
}

/// Copies from off-site storage that a stop of the panel cut off pin chunks until they are dropped.
pub(super) fn clear_pending_pulls(root: &Path) -> Result<()> {
	for dir in relocate::instance_dirs(root)? {
		if let Err(error) = manifest::clear_pending(&dir.join(SNAPSHOTS_DIR)) {
			tracing::warn!(%error, dir = %dir.display(), "could not drop an unfinished copy from off-site storage");
		}
	}
	Ok(())
}
