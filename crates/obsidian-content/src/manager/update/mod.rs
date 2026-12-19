mod apply;
mod files;
mod select;
mod store;
#[cfg(test)]
mod tests;

use std::future;
use std::sync::Arc;

use futures_util::{StreamExt, stream};
use obsidian_common::{CommonError, Result, TaskHandle, UserId};
use obsidian_instances::InstanceManager;
use tracing::warn;

pub use apply::{StagedFailure, StagedReport};
use apply::Fetched;
use select::pick_update;

use super::{ContentManager, cache::get_or_fetch, store as content_store};
use crate::model::{ContentSettings, ContentUpdate, InstalledContent, ProjectVersion, ReleaseChannel, VersionFilter};
use crate::platform::{Kind, Platform};

const UPDATE_CONCURRENCY: usize = 4;

pub trait ServerActivity: Send + Sync {
	fn is_active(&self, instance_id: i64) -> bool;
}

impl ServerActivity for InstanceManager {
	fn is_active(&self, instance_id: i64) -> bool {
		self.is_active_instance(instance_id)
	}
}

impl ContentManager {
	pub fn set_server_activity(&self, activity: Arc<dyn ServerActivity>) {
		let _ = self.activity.set(activity);
	}

	pub(crate) fn is_server_active(&self, instance_id: i64) -> bool {
		self.activity.get().is_some_and(|activity| activity.is_active(instance_id))
	}

	pub async fn settings(&self, instance_id: i64) -> Result<ContentSettings> {
		content_store::instance(self.db.pool(), instance_id).await?;
		Ok(ContentSettings {
			channel: store::channel(self.db.pool(), instance_id).await?,
		})
	}

	pub async fn set_settings(&self, instance_id: i64, settings: ContentSettings) -> Result<ContentSettings> {
		content_store::instance(self.db.pool(), instance_id).await?;
		store::set_channel(self.db.pool(), instance_id, settings.channel).await?;
		Ok(settings)
	}

	pub async fn updates(&self, instance_id: i64) -> Result<Vec<ContentUpdate>> {
		let (loader, mc_version) = content_store::instance(self.db.pool(), instance_id).await?;
		let channel = store::channel(self.db.pool(), instance_id).await?;
		let filter = VersionFilter {
			mc_version: crate::manager::compat::game_version(loader, &mc_version),
			loader: Some(loader),
			kind: None,
		};
		let tracked: Vec<InstalledContent> = content_store::list(self.db.pool(), instance_id)
			.await?
			.into_iter()
			.filter(|item| !item.pinned && item.platform.is_some() && item.project_id.is_some() && item.version_id.is_some())
			.collect();
		let filter = &filter;
		let updates = stream::iter(tracked)
			.map(|item| self.check_update(item, filter, channel))
			.buffer_unordered(UPDATE_CONCURRENCY)
			.filter_map(future::ready)
			.collect()
			.await;
		Ok(updates)
	}

	pub async fn apply_update(
		&self,
		instance_id: i64,
		mod_id: i64,
		version_id: &str,
		owner: Option<UserId>,
	) -> Result<InstalledContent> {
		let item = self.get(instance_id, mod_id).await?;
		let task = self
			.tasks
			.create("content.update", format!("Updating {}", item.filename), owner);
		let outcome = self.download_update(item, version_id, &task).await;
		match &outcome {
			Ok(updated) => {
				if updated.staged.is_some() {
					task.progress(1.0, "Staged until the server restarts");
				}
				task.finish(serde_json::to_value(updated).unwrap_or_default());
			}
			Err(error) => task.fail(error),
		}
		outcome
	}

	pub async fn update_all(&self, instance_id: i64, owner: Option<UserId>) -> Result<Vec<InstalledContent>> {
		let mut updated = Vec::new();
		for update in self.updates(instance_id).await? {
			match self
				.apply_update(instance_id, update.mod_id, &update.latest.id, owner)
				.await
			{
				Ok(item) => updated.push(item),
				Err(error) => warn!(filename = %update.filename, %error, "content update failed"),
			}
		}
		Ok(updated)
	}

	async fn download_update(&self, item: InstalledContent, version_id: &str, task: &TaskHandle) -> Result<InstalledContent> {
		let (Some(platform), Some(project_id)) = (item.platform, item.project_id.as_deref()) else {
			return Err(CommonError::Invalid(format!(
				"'{}' is not linked to a platform",
				item.filename
			)));
		};
		let provider = self.provider(platform)?.clone();
		let download = self
			.fetch_version(provider.as_ref(), project_id, version_id, task)
			.await?;
		let fetched = Fetched {
			file_name: &download.version.file_name,
			version_id,
			bytes: &download.bytes,
			icon: download.icon.as_deref(),
		};
		self.commit_version(item.instance_id, item.id, fetched).await
	}

	async fn release(&self, platform: Platform, project_id: &str, version_id: &str) -> Result<ProjectVersion> {
		let provider = self.provider(platform)?;
		get_or_fetch(
			&self.caches.releases,
			(platform, project_id.to_owned(), version_id.to_owned()),
			provider.version(project_id, version_id),
		)
		.await
	}

	async fn check_update(&self, item: InstalledContent, filter: &VersionFilter, channel: ReleaseChannel) -> Option<ContentUpdate> {
		let platform = item.platform?;
		let project_id = item.project_id.as_deref()?;
		let current_id = item.version_id.clone()?;
		let filter = VersionFilter {
			mc_version: filter.mc_version.clone(),
			loader: filter.loader.filter(|_| item.kind != Kind::DataPack),
			kind: Some(item.kind),
		};
		let versions = match self.versions(platform, project_id, &filter).await {
			Ok(versions) => versions,
			Err(error) => {
				warn!(filename = %item.filename, %error, "update check failed");
				return None;
			}
		};
		let current = match versions.iter().find(|version| version.id == current_id) {
			Some(version) => version.clone(),
			None => match self.release(platform, project_id, &current_id).await {
				Ok(version) => version,
				Err(error) => {
					warn!(filename = %item.filename, %error, "installed version lookup failed");
					return None;
				}
			},
		};
		let staged_id = item
			.staged
			.as_ref()
			.filter(|staged| !staged.revert)
			.and_then(|staged| staged.version_id.as_deref());
		let latest = pick_update(versions, &current, staged_id, channel)?;
		Some(ContentUpdate {
			mod_id: item.id,
			filename: item.filename,
			current_version_id: current_id,
			current_version_number: current.version_number,
			latest,
		})
	}
}
