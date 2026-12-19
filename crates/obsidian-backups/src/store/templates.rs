use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{Result, TaskHandle};
use tokio::sync::OwnedRwLockReadGuard;

use super::{BackupStore, CHUNKS_DIR, SNAPSHOTS_DIR, blocking, new_snapshot_id, read_guard, sweep_chunks, write_guard};
use crate::chunks::{ChunkStore, dir_size};
use crate::model::SnapshotInfo;
use crate::{manifest, restore, snapshot};

/// Server templates share one chunk store beside the servers' backups, so templates made from similar servers cost
/// little extra space. Each template is one snapshot.
pub(crate) const TEMPLATES_DIR: &str = "templates";
const TEMPLATE_LABEL: &str = "template";

struct TemplateRepo {
	chunks: ChunkStore,
	snapshots: PathBuf,
	_root: OwnedRwLockReadGuard<PathBuf>,
}

impl BackupStore {
	/// Stores the files of `source` as a new template, leaving out what `excludes` matches.
	pub async fn save_template(&self, source: PathBuf, excludes: Vec<String>, task: &TaskHandle) -> Result<SnapshotInfo> {
		let repo = self.template_repo().await;
		let lock = Arc::clone(&self.templates);
		let (id, task) = (new_snapshot_id(), task.clone());
		blocking(move || {
			let _guard = read_guard(&lock);
			let built = snapshot::build(&source, &repo.chunks, excludes, id, TEMPLATE_LABEL, &task)?;
			manifest::write(&repo.snapshots, &built)?;
			Ok(built.info())
		})
		.await
	}

	/// Writes a template into `target`, which should be the empty folder of a new server.
	pub async fn restore_template(&self, id: &str, target: PathBuf, task: &TaskHandle) -> Result<()> {
		manifest::check_id(id)?;
		let repo = self.template_repo().await;
		let lock = Arc::clone(&self.templates);
		let (id, task) = (id.to_owned(), task.clone());
		blocking(move || {
			let _guard = read_guard(&lock);
			let built = manifest::read(&repo.snapshots, &id)?;
			restore::restore(&built, &repo.chunks, &target, None, &task)
		})
		.await
	}

	pub async fn remove_template(&self, id: &str) -> Result<()> {
		manifest::check_id(id)?;
		let repo = self.template_repo().await;
		let lock = Arc::clone(&self.templates);
		let id = id.to_owned();
		blocking(move || {
			let _guard = write_guard(&lock);
			manifest::remove(&repo.snapshots, &id)?;
			sweep_chunks(&repo.chunks, &repo.snapshots)?;
			Ok(())
		})
		.await
	}

	/// The template ids whose files are on disk. A template saved by a panel that stopped before its database was
	/// written is on disk without a record, and one whose files were removed by hand has a record without files.
	pub async fn template_ids(&self) -> Result<Vec<String>> {
		let repo = self.template_repo().await;
		blocking(move || manifest::list_ids(&repo.snapshots)).await
	}

	/// Space the templates take on disk, after deduplication and compression.
	pub async fn templates_size(&self) -> Result<u64> {
		let repo = self.template_repo().await;
		blocking(move || Ok(repo.chunks.size() + dir_size(&repo.snapshots))).await
	}

	async fn template_repo(&self) -> TemplateRepo {
		let root = Arc::clone(&self.root).read_owned().await;
		let dir = root.join(TEMPLATES_DIR);
		TemplateRepo { chunks: ChunkStore::new(dir.join(CHUNKS_DIR)), snapshots: dir.join(SNAPSHOTS_DIR), _root: root }
	}
}

