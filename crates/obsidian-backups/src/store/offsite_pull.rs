use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{StreamExt, TryStreamExt, stream};
use obsidian_common::{CommonError, InstanceId, Result, TaskHandle};

use super::offsite::{Connection, TRANSFERS, chunk_hashes};
use super::{BackupStore, blocking, read_guard, sweep, write_guard};
use crate::index;
use crate::manifest::{self, Manifest};
use crate::model::SnapshotInfo;

impl BackupStore {
	/// Copies an off-site backup back into this panel's backup folder, fetching only the chunks it does not hold. A backup
	/// that is still here is left as it is. Backup limits do not apply, because this brings back a backup, not a new one.
	pub async fn pull_offsite(&self, instance: InstanceId, id: &str, task: &TaskHandle) -> Result<SnapshotInfo> {
		manifest::check_id(id)?;
		if let Ok(info) = index::find(self.db.pool(), instance, id).await {
			return Ok(info);
		}
		task.progress(0.0, "Connecting to off-site storage");
		let connection = self.connect_offsite(instance).await?;
		task.progress(0.0, "Reading the backup's index");
		let built = connection.target.manifest(&connection.folder, id).await?;
		let hashes = chunk_hashes(&built);
		if !hashes.iter().all(|hash| is_chunk_hash(hash)) {
			return Err(CommonError::Other(format!("the off-site index of snapshot {id} names a chunk that cannot exist")));
		}
		let info = built.info();
		self.stage_pull(instance, built).await?;
		let fetched = task.cancellable(self.fetch_chunks(instance, &connection, hashes, task)).await;
		let finished = match fetched {
			Ok(()) => self.commit_pull(instance, id).await,
			Err(error) => Err(error),
		};
		if let Err(error) = finished {
			if let Err(cleanup) = self.abandon_pull(instance, id).await {
				tracing::warn!(%cleanup, instance, snapshot = %id, "could not clean up an unfinished copy from off-site storage");
			}
			return Err(error);
		}
		index::insert(self.db.pool(), instance, &info, None).await?;
		Ok(info)
	}

	/// Restores an off-site backup into `target`, copying it back first when the panel no longer has it.
	pub async fn restore_offsite(
		&self,
		instance: InstanceId,
		id: &str,
		target: PathBuf,
		subpath: Option<String>,
		task: &TaskHandle,
	) -> Result<()> {
		self.pull_offsite(instance, id, task).await?;
		task.progress(0.0, "Restoring");
		self.restore(instance, id, target, subpath, task).await
	}

	async fn fetch_chunks(&self, instance: InstanceId, connection: &Connection, hashes: BTreeSet<String>, task: &TaskHandle) -> Result<()> {
		let repo = self.repo(instance).await;
		let missing: Vec<String> =
			blocking(move || Ok(hashes.into_iter().filter(|hash| !repo.chunks.contains(hash)).collect())).await?;
		let total = missing.len();
		let done = AtomicUsize::new(0);
		let target = &connection.target;
		stream::iter(missing)
			.map(|hash| {
				let done = &done;
				async move {
					let key = target.layout.chunk(&connection.folder, &target.vault.chunk_name(&hash));
					let sealed = target.objects.get(&key).await?.ok_or_else(|| {
						CommonError::NotFound(format!("chunk {hash} is missing from off-site storage, so this backup cannot be restored"))
					})?;
					let packed = target.vault.open(hash.as_bytes(), &sealed)?;
					self.store_packed(instance, hash, packed).await?;
					let fetched = done.fetch_add(1, Ordering::Relaxed) + 1;
					task.progress(fetched as f32 / total.max(1) as f32, format!("Downloading {fetched} of {total} chunks"));
					Ok::<_, CommonError>(())
				}
			})
			.buffer_unordered(TRANSFERS)
			.try_collect()
			.await
	}

	async fn store_packed(&self, instance: InstanceId, hash: String, packed: Vec<u8>) -> Result<()> {
		let repo = self.repo(instance).await;
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			repo.chunks.put_packed(&hash, &packed)
		})
		.await
	}

	async fn stage_pull(&self, instance: InstanceId, built: Manifest) -> Result<()> {
		let repo = self.repo(instance).await;
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			manifest::write_pending(&repo.snapshots, &built)
		})
		.await
	}

	async fn commit_pull(&self, instance: InstanceId, id: &str) -> Result<()> {
		let repo = self.repo(instance).await;
		let id = id.to_owned();
		blocking(move || {
			let _guard = read_guard(&repo.lock);
			manifest::commit_pending(&repo.snapshots, &id)
		})
		.await
	}

	async fn abandon_pull(&self, instance: InstanceId, id: &str) -> Result<()> {
		let repo = self.repo(instance).await;
		let id = id.to_owned();
		blocking(move || {
			let _guard = write_guard(&repo.lock);
			manifest::remove_pending(&repo.snapshots, &id)?;
			sweep(&repo).map(drop)
		})
		.await
	}
}

fn is_chunk_hash(hash: &str) -> bool {
	hash.len() == blake3::OUT_LEN * 2 && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
