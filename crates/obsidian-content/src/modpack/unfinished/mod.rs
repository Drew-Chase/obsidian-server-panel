//! Modpack installs that stopped early or left files missing. Each one is tracked per server until it
//! finishes, so it can be resumed, completed by hand, or removed.

mod files;
mod steps;
mod store;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::Arc;

use obsidian_common::{CommonError, Result, TaskHandle, UserId};
use obsidian_instances::{CreateInstance, Instance, InstanceManager};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::manager::ContentManager;
use crate::platform::Platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallSource {
	/// A client modpack whose files are downloaded one by one.
	Client,
	/// An official server pack, unpacked and then installed.
	ServerPack,
	/// A server pack built from a client modpack. It cannot be built again once its draft is gone.
	Builder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallStep {
	Files,
	Overrides,
	Extract,
	Install,
	Build,
	Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FileOrigin {
	Direct { url: String, sha1: Option<String> },
	Platform {
		#[schema(value_type = u8)]
		platform: Platform,
		project_id: String,
		version_id: String,
	},
	Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PendingFile {
	pub key: String,
	pub label: String,
	pub origin: FileOrigin,
	/// Where the file goes, relative to the server folder, once it is known.
	pub target: Option<String>,
	pub sha1: Option<String>,
	pub sha256: Option<String>,
	/// Where to download the file by hand.
	pub page_url: Option<String>,
	/// The author does not allow automatic downloads.
	#[serde(default)]
	pub blocked: bool,
	pub error: Option<String>,
}

impl PendingFile {
	pub(crate) fn new(key: usize, label: String, origin: FileOrigin, target: Option<String>) -> Self {
		Self {
			key: key.to_string(),
			label,
			origin,
			target,
			sha1: None,
			sha256: None,
			page_url: None,
			blocked: false,
			error: None,
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Progress {
	pub source: InstallSource,
	pub step: InstallStep,
	#[serde(default)]
	pub files: Vec<PendingFile>,
	#[serde(default)]
	pub prepared_id: Option<String>,
	#[serde(default)]
	pub script_digest: Option<String>,
}

impl Progress {
	pub(crate) fn new(source: InstallSource, step: InstallStep) -> Self {
		Self { source, step, files: Vec::new(), prepared_id: None, script_digest: None }
	}

	fn finished(&self) -> bool {
		self.step == InstallStep::Done && self.files.is_empty()
	}

	fn resumable(&self) -> bool {
		self.step != InstallStep::Build
	}
}

#[derive(Debug, Clone)]
pub(crate) struct Tracked {
	pub instance_id: i64,
	pub owner: UserId,
	pub platform: Platform,
	pub project_id: String,
	pub version_id: String,
	pub progress: Progress,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UnfinishedInstall {
	pub instance_id: i64,
	pub instance_name: String,
	/// The server's current owner, who may remove it.
	pub owner_id: i64,
	#[schema(value_type = u8)]
	pub platform: Platform,
	pub project_id: String,
	pub version_id: String,
	pub source: InstallSource,
	/// The next step to run. `done` means only the listed files are missing.
	pub step: InstallStep,
	pub running: bool,
	/// Whether resuming can finish the remaining steps. When false the server can only be completed by hand or removed.
	pub resumable: bool,
	pub error: Option<String>,
	pub files: Vec<PendingFile>,
	pub updated_at: i64,
}

impl TryFrom<store::Row> for UnfinishedInstall {
	type Error = CommonError;

	fn try_from(row: store::Row) -> Result<Self> {
		let tracked = row.tracked()?;
		Ok(Self {
			instance_id: row.instance_id,
			instance_name: row.instance_name,
			owner_id: row.instance_owner,
			platform: tracked.platform,
			project_id: tracked.project_id,
			version_id: tracked.version_id,
			source: tracked.progress.source,
			step: tracked.progress.step,
			running: row.running,
			resumable: tracked.progress.resumable(),
			error: row.error,
			files: tracked.progress.files,
			updated_at: row.updated_at,
		})
	}
}

impl ContentManager {
	pub async fn unfinished_installs(&self) -> Result<Vec<UnfinishedInstall>> {
		store::list(self.db.pool()).await?.into_iter().map(UnfinishedInstall::try_from).collect()
	}

	pub async fn unfinished_install(&self, instance_id: i64) -> Result<UnfinishedInstall> {
		store::get(self.db.pool(), instance_id)
			.await?
			.ok_or_else(|| CommonError::NotFound("unfinished modpack install".into()))?
			.try_into()
	}

	/// Forgets an install and keeps the server as it is, missing files included.
	pub async fn forget_install(&self, instance_id: i64) -> Result<()> {
		store::remove_idle(self.db.pool(), instance_id).await
	}

	/// Refuses while an install or resume is writing into the server.
	pub async fn ensure_install_idle(&self, instance_id: i64) -> Result<()> {
		if store::is_running(self.db.pool(), instance_id).await? {
			return Err(store::running());
		}
		Ok(())
	}

	pub async fn recover_installs(&self) -> Result<()> {
		let stopped = store::recover(self.db.pool()).await?;
		if stopped > 0 {
			tracing::warn!(stopped, "modpack installs were interrupted by a restart and can be resumed");
		}
		Ok(())
	}

	/// Continues an install from its next step, or downloads the listed files again once only files are missing.
	pub async fn resume_install(&self, instances: Arc<InstanceManager>, user: UserId, instance_id: i64, keys: Option<Vec<String>>) -> Result<u64> {
		let view = self.unfinished_install(instance_id).await?;
		if !view.resumable {
			return Err(CommonError::Conflict(
				"this server pack build stopped early and cannot be resumed; remove the server and build it again".into(),
			));
		}
		store::claim(self.db.pool(), instance_id, true).await?;
		let title = match view.step {
			InstallStep::Done => format!("Downloading missing files for {}", view.instance_name),
			_ => format!("Resuming the install of {}", view.instance_name),
		};
		let task = self.tasks.create("modpack.resume", title, Some(user));
		let id = task.id();
		let manager = self.clone();
		tokio::spawn(async move {
			let keys = keys.map(|keys| keys.into_iter().collect::<HashSet<_>>());
			let work = manager.continue_install(&instances, instance_id, keys, &task);
			match task.cancellable(work).await {
				Ok(result) => task.finish(result),
				Err(error) => {
					manager.stop_tracking(instance_id, &error).await;
					task.fail(error);
				}
			}
		});
		Ok(id)
	}

	async fn continue_install(
		&self,
		instances: &InstanceManager,
		instance_id: i64,
		keys: Option<HashSet<String>>,
		task: &TaskHandle,
	) -> Result<Value> {
		let row = store::get(self.db.pool(), instance_id)
			.await?
			.ok_or_else(|| CommonError::NotFound("unfinished modpack install".into()))?;
		let mut tracked = row.tracked()?;
		let directory = instances.get(instance_id).await?.directory;
		let retry_only = tracked.progress.step == InstallStep::Done;
		let mut installed = self.advance(instances, &mut tracked, &directory, None, task).await?;
		if retry_only {
			installed += self.fetch_pending(&mut tracked, &directory, keys.as_ref(), task, (0.05, 0.95)).await?;
		}
		self.settle(&tracked).await?;
		Ok(json!({
			"instance_id": instance_id,
			"installed": installed,
			"failed": failures(&tracked.progress),
			"unfinished": !tracked.progress.finished(),
			"warnings": [],
		}))
	}

	/// Creates the server for an install and starts tracking it in the same uncancellable step, so no
	/// server is left behind without a way to resume or remove it.
	pub(crate) async fn create_tracked(
		&self,
		instances: &InstanceManager,
		request: CreateInstance,
		owner: UserId,
		task: &TaskHandle,
		origin: (Platform, &str, &str),
		progress: Progress,
	) -> Result<(Instance, Tracked)> {
		task.shield(async {
			let instance = instances.create(request, owner).await?;
			task.set_created(instance.id);
			let (platform, project_id, version_id) = origin;
			let tracked = Tracked {
				instance_id: instance.id,
				owner,
				platform,
				project_id: project_id.to_owned(),
				version_id: version_id.to_owned(),
				progress,
			};
			store::insert(self.db.pool(), &tracked).await?;
			Ok((instance, tracked))
		})
		.await
	}

	pub(crate) async fn save_tracked(&self, tracked: &Tracked) -> Result<()> {
		store::save(self.db.pool(), tracked.instance_id, &tracked.progress).await
	}

	/// Ends the run: a finished install stops being tracked, an incomplete one waits for the user.
	pub(crate) async fn settle(&self, tracked: &Tracked) -> Result<()> {
		let pool = self.db.pool();
		if tracked.progress.finished() {
			return store::remove(pool, tracked.instance_id).await;
		}
		store::save(pool, tracked.instance_id, &tracked.progress).await?;
		store::release(pool, tracked.instance_id).await
	}

	/// Leaves a stopped install for the user to resume or remove.
	pub(crate) async fn stop_tracking(&self, instance_id: i64, error: &CommonError) {
		let message = match error {
			CommonError::Cancelled => "the install was cancelled".to_owned(),
			error => files::reason(error),
		};
		if let Err(error) = store::stop(self.db.pool(), instance_id, &message).await {
			tracing::warn!(%error, instance = instance_id, "could not record the stopped modpack install");
		}
	}
}

pub(crate) fn failures(progress: &Progress) -> Vec<Value> {
	progress
		.files
		.iter()
		.map(|file| json!({ "file": file.label, "error": file.error.clone().unwrap_or_default() }))
		.collect()
}
