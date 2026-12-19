use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, ensure_room};
use serde::Serialize;
use tracing::warn;
use utoipa::ToSchema;

use super::files::{Slot, clear_dir, fresh_dir, move_file, plain, slot_dir, swap_files, with_state};
use super::store::{self as history, Applied};
use crate::manager::{ContentManager, content_filename, store};
use crate::model::InstalledContent;

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct StagedReport {
	pub applied: Vec<String>,
	pub failed: Vec<StagedFailure>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StagedFailure {
	pub filename: String,
	pub error: String,
}

pub(crate) struct Fetched<'a> {
	pub file_name: &'a str,
	pub version_id: &'a str,
	pub bytes: &'a [u8],
	pub icon: Option<&'a [u8]>,
}

struct Replacement<'a> {
	base: &'a str,
	version_id: Option<&'a str>,
	staging: PathBuf,
	icon: Option<Vec<u8>>,
	keep_current: bool,
	origin: Option<PathBuf>,
}

impl ContentManager {
	pub(crate) async fn commit_version(&self, instance_id: i64, mod_id: i64, fetched: Fetched<'_>) -> Result<InstalledContent> {
		let _files = self.files.lock().await;
		let item = self.get(instance_id, mod_id).await?;
		let base = content_filename(item.kind, fetched.file_name)?;
		if self.is_server_active(instance_id) {
			let dir = self.slot(instance_id, Slot::Staged, mod_id);
			ensure_room(&dir, fetched.bytes.len() as u64, "this update")?;
			fresh_dir(&dir).await?;
			tokio::fs::write(dir.join(base), fetched.bytes).await?;
			history::set_staged(self.db.pool(), mod_id, base, fetched.version_id).await?;
			return self.get(instance_id, mod_id).await;
		}
		let staging = self.file_path(instance_id, item.kind, &format!("{base}.part")).await?;
		ensure_room(&staging, fetched.bytes.len() as u64, "this update")?;
		tokio::fs::write(&staging, fetched.bytes).await?;
		let replacement = Replacement {
			base,
			version_id: Some(fetched.version_id),
			staging,
			icon: fetched.icon.map(<[u8]>::to_vec),
			keep_current: true,
			origin: None,
		};
		self.replace(&item, replacement).await
	}

	pub async fn apply_staged(&self, instance_id: i64) -> Result<StagedReport> {
		let _files = self.files.lock().await;
		let mut report = StagedReport::default();
		for item in store::list_staged(self.db.pool(), instance_id).await? {
			match self.apply_staged_item(&item).await {
				Ok(applied) => report.applied.push(applied.filename),
				Err(error) => {
					warn!(filename = %item.filename, %error, "staged content change failed");
					report.failed.push(StagedFailure {
						filename: item.filename,
						error: error.to_string(),
					});
				}
			}
		}
		Ok(report)
	}

	pub async fn apply_staged_now(&self, instance_id: i64) -> Result<StagedReport> {
		if self.is_server_active(instance_id) {
			return Err(CommonError::Conflict("staged changes apply when the server next starts; stop it first".into()));
		}
		self.apply_staged(instance_id).await
	}

	pub async fn discard_staged(&self, instance_id: i64) -> Result<()> {
		let _files = self.files.lock().await;
		for item in store::list_staged(self.db.pool(), instance_id).await? {
			self.drop_staged(&item).await?;
		}
		Ok(())
	}

	pub async fn undo(&self, instance_id: i64, mod_id: i64) -> Result<InstalledContent> {
		let _files = self.files.lock().await;
		let item = self.get(instance_id, mod_id).await?;
		if item.staged.is_some() {
			self.drop_staged(&item).await?;
		} else if item.previous.is_none() {
			return Err(CommonError::Conflict(format!("'{}' has no earlier version to go back to", item.filename)));
		} else if self.is_server_active(instance_id) {
			history::set_staged_revert(self.db.pool(), mod_id).await?;
		} else {
			return self.revert(&item).await;
		}
		self.get(instance_id, mod_id).await
	}

	pub async fn set_pinned(&self, instance_id: i64, mod_id: i64, pinned: bool) -> Result<InstalledContent> {
		self.get(instance_id, mod_id).await?;
		history::set_pinned(self.db.pool(), mod_id, pinned).await?;
		self.get(instance_id, mod_id).await
	}

	pub(crate) async fn forget_history(&self, instance_id: i64, mod_id: i64) -> Result<()> {
		history::clear_history(self.db.pool(), mod_id).await?;
		self.forget_files(instance_id, mod_id).await
	}

	pub(crate) async fn forget_files(&self, instance_id: i64, mod_id: i64) -> Result<()> {
		clear_dir(&self.slot(instance_id, Slot::Staged, mod_id)).await?;
		clear_dir(&self.slot(instance_id, Slot::Previous, mod_id)).await
	}

	async fn drop_staged(&self, item: &InstalledContent) -> Result<()> {
		clear_dir(&self.slot(item.instance_id, Slot::Staged, item.id)).await?;
		history::clear_staged(self.db.pool(), item.id).await
	}

	async fn apply_staged_item(&self, item: &InstalledContent) -> Result<InstalledContent> {
		let Some(staged) = &item.staged else {
			return Ok(item.clone());
		};
		if staged.revert {
			return self.revert(item).await;
		}
		let base = content_filename(item.kind, &staged.filename)?;
		let source = self.slot(item.instance_id, Slot::Staged, item.id).join(base);
		let Some(staging) = self.take(item, &source, base).await? else {
			self.drop_staged(item).await?;
			return Err(CommonError::NotFound(format!("the staged file for '{}'", item.filename)));
		};
		let (icon, _) = self.extract_metadata(&staging).await;
		let replacement = Replacement {
			base,
			version_id: staged.version_id.as_deref(),
			staging,
			icon,
			keep_current: true,
			origin: Some(source.clone()),
		};
		self.replace(item, replacement).await
	}

	async fn revert(&self, item: &InstalledContent) -> Result<InstalledContent> {
		let Some(previous) = &item.previous else {
			return Err(CommonError::Conflict(format!("'{}' has no earlier version to go back to", item.filename)));
		};
		let base = content_filename(item.kind, &previous.filename)?;
		let source = self.slot(item.instance_id, Slot::Previous, item.id).join(base);
		let Some(staging) = self.take(item, &source, base).await? else {
			self.forget_history(item.instance_id, item.id).await?;
			return Err(CommonError::Conflict(format!("the earlier file of '{}' is no longer available", item.filename)));
		};
		let (icon, _) = self.extract_metadata(&staging).await;
		let replacement = Replacement {
			base,
			version_id: previous.version_id.as_deref(),
			staging,
			icon,
			keep_current: false,
			origin: Some(source.clone()),
		};
		self.replace(item, replacement).await
	}

	async fn take(&self, item: &InstalledContent, source: &Path, base: &str) -> Result<Option<PathBuf>> {
		if !tokio::fs::try_exists(source).await? {
			return Ok(None);
		}
		let staging = self.file_path(item.instance_id, item.kind, &format!("{base}.part")).await?;
		move_file(source, &staging).await?;
		Ok(Some(staging))
	}

	async fn replace(&self, item: &InstalledContent, replacement: Replacement<'_>) -> Result<InstalledContent> {
		let outcome = self.swap_in(item, &replacement).await;
		if outcome.is_err() {
			let returned = match &replacement.origin {
				Some(origin) => move_file(&replacement.staging, origin).await.is_ok(),
				None => false,
			};
			if !returned {
				let _ = tokio::fs::remove_file(&replacement.staging).await;
			}
		}
		outcome
	}

	async fn swap_in(&self, item: &InstalledContent, replacement: &Replacement<'_>) -> Result<InstalledContent> {
		let target = with_state(replacement.base, item.enabled);
		let old_path = self.file_path(item.instance_id, item.kind, &item.filename).await?;
		let new_path = self.file_path(item.instance_id, item.kind, &target).await?;
		if target != item.filename && tokio::fs::try_exists(&new_path).await? {
			return Err(CommonError::Conflict(format!("'{target}' already exists")));
		}
		let previous_dir = self.slot(item.instance_id, Slot::Previous, item.id);
		let pending_dir = previous_dir.with_extension("new");
		let current = plain(&item.filename);
		let keep_at = if replacement.keep_current {
			fresh_dir(&pending_dir).await?;
			Some(pending_dir.join(current))
		} else {
			None
		};
		let had_old = match swap_files(&replacement.staging, &old_path, &new_path, keep_at.as_deref()).await {
			Ok(had_old) => had_old,
			Err(error) => {
				let _ = clear_dir(&pending_dir).await;
				return Err(error);
			}
		};
		let kept = replacement.keep_current && had_old && promote(&pending_dir, &previous_dir).await;
		if !kept {
			let _ = clear_dir(&pending_dir).await;
			let _ = clear_dir(&previous_dir).await;
		}
		let _ = clear_dir(&self.slot(item.instance_id, Slot::Staged, item.id)).await;
		let applied = Applied {
			filename: &target,
			version_id: replacement.version_id,
			previous: kept.then_some((current, item.version_id.as_deref())),
			icon: replacement.icon.as_deref(),
		};
		history::record_applied(self.db.pool(), item.id, &applied).await?;
		self.get(item.instance_id, item.id).await
	}

	fn slot(&self, instance_id: i64, slot: Slot, mod_id: i64) -> PathBuf {
		slot_dir(&self.paths.instance_dir(instance_id), slot, mod_id)
	}
}

async fn promote(pending: &Path, previous: &Path) -> bool {
	if let Err(error) = clear_dir(previous).await {
		warn!(%error, "could not clear the earlier content version");
		return false;
	}
	match tokio::fs::rename(pending, previous).await {
		Ok(()) => true,
		Err(error) => {
			warn!(%error, "could not keep the earlier content version");
			false
		}
	}
}
