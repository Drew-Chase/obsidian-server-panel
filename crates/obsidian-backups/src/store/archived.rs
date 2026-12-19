use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use obsidian_common::{InstanceId, Result, TaskHandle, ensure_room};

use super::{BackupStore, CHUNKS_DIR, SNAPSHOTS_DIR, blocking, read_guard, write_guard};
use crate::chunks::ChunkStore;
use crate::model::{ArchivedServer, ServerRecord};
use crate::{archive, index, manifest, restore};

impl BackupStore {
	/// Sets aside the backups of a server that was just deleted. Returns the key of the kept set, or `None` when the
	/// server had no backups.
	pub async fn keep_deleted(&self, instance: InstanceId, record: &ServerRecord) -> Result<Option<String>> {
		let repo = self.repo(instance).await;
		let record = record.clone();
		let key = blocking(move || {
			let _guard = write_guard(&repo.lock);
			archive::archive(&repo._root, instance, Some(&record))
		})
		.await?;
		self.forget(instance).await?;
		Ok(key)
	}

	/// Removes every backup of a server that was just deleted.
	pub async fn discard_deleted(&self, instance: InstanceId) -> Result<()> {
		let repo = self.repo(instance).await;
		blocking(move || {
			let _guard = write_guard(&repo.lock);
			archive::remove_tree(&repo.dir)
		})
		.await?;
		self.purge_offsite_later(instance);
		self.forget(instance).await
	}

	pub async fn deleted_servers(&self) -> Result<Vec<ArchivedServer>> {
		let root = Arc::clone(&self.root).read_owned().await;
		blocking(move || archive::list(&root)).await
	}

	pub async fn deleted_server(&self, key: &str) -> Result<ArchivedServer> {
		archive::check_key(key)?;
		let root = Arc::clone(&self.root).read_owned().await;
		let key = key.to_owned();
		blocking(move || archive::load(&root, &key)).await
	}

	pub async fn remove_deleted(&self, key: &str) -> Result<()> {
		archive::check_key(key)?;
		let root = Arc::clone(&self.root).read_owned().await;
		let lock = self.archive_lock(key);
		let owned = key.to_owned();
		blocking(move || {
			let _guard = write_guard(&lock);
			archive::remove(&root, &owned)
		})
		.await?;
		self.archives.lock().unwrap_or_else(PoisonError::into_inner).remove(key);
		Ok(())
	}

	/// Writes a snapshot of a deleted server into `target`, which should be the empty folder of a new server.
	pub async fn restore_deleted(&self, key: &str, id: &str, target: PathBuf, task: &TaskHandle) -> Result<()> {
		archive::check_key(key)?;
		manifest::check_id(id)?;
		let root = Arc::clone(&self.root).read_owned().await;
		let lock = self.archive_lock(key);
		let (dir, id, task) = (archive::dir(&root, key), id.to_owned(), task.clone());
		blocking(move || {
			let _root = root;
			let _guard = read_guard(&lock);
			let built = manifest::read(&dir.join(SNAPSHOTS_DIR), &id)?;
			ensure_room(&target, restore::space_needed(&built, &target, None), "this restore")?;
			restore::restore(&built, &ChunkStore::new(dir.join(CHUNKS_DIR)), &target, None, &task)
		})
		.await
	}

	pub async fn export_deleted_zip<W>(&self, key: &str, id: &str, writer: W) -> Result<()>
	where
		W: Write + Send + 'static,
	{
		archive::check_key(key)?;
		manifest::check_id(id)?;
		let root = Arc::clone(&self.root).read_owned().await;
		let lock = self.archive_lock(key);
		let (dir, id) = (archive::dir(&root, key), id.to_owned());
		blocking(move || {
			let _root = root;
			let _guard = read_guard(&lock);
			let built = manifest::read(&dir.join(SNAPSHOTS_DIR), &id)?;
			restore::export_zip(&built, &ChunkStore::new(dir.join(CHUNKS_DIR)), writer)
		})
		.await
	}

	async fn forget(&self, instance: InstanceId) -> Result<()> {
		self.damaged().remove(&instance);
		self.locks.lock().unwrap_or_else(PoisonError::into_inner).remove(&instance);
		index::forget_instance(self.db.pool(), instance).await
	}

	fn archive_lock(&self, key: &str) -> Arc<RwLock<()>> {
		let mut archives = self.archives.lock().unwrap_or_else(PoisonError::into_inner);
		Arc::clone(archives.entry(key.to_owned()).or_default())
	}
}
