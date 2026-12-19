use std::sync::Arc;

use obsidian_auth::AuthService;
use obsidian_backups::{BackupStore, SnapshotInfo};
use obsidian_common::{CommonError, EventBus, InstanceId, Result, TaskHandle, TaskRegistry, UserId};
use obsidian_instances::{InstanceManager, Operation};
use serde_json::json;

use crate::schedule_executor::backups_topic;

const FAILED_KIND: &str = "backup.offsite_failed";

/// Copies backups to off-site storage and back as background tasks.
pub struct OffsiteJobs {
	tasks: TaskRegistry,
	backups: Arc<BackupStore>,
	bus: EventBus,
	auth: Arc<AuthService>,
}

impl OffsiteJobs {
	pub fn new(tasks: TaskRegistry, backups: Arc<BackupStore>, bus: EventBus, auth: Arc<AuthService>) -> Self {
		Self { tasks, backups, bus, auth }
	}

	/// Copies a new manual or scheduled backup off-site when the panel does that on its own.
	pub fn after_backup(&self, instance: InstanceId, snapshot: &SnapshotInfo, owner: Option<UserId>) {
		if self.backups.offsite_auto_upload() {
			self.upload(instance, &snapshot.id, owner, true);
		}
	}

	/// Starts copying a backup off-site and returns the task id. Admins hear about automatic copies that fail, because
	/// nobody is watching those tasks.
	pub fn upload(&self, instance: InstanceId, snapshot: &str, owner: Option<UserId>, automatic: bool) -> u64 {
		let task = self.tasks.create("backup_upload", format!("Copy backup {} off-site", short(snapshot)), owner);
		let task_id = task.id();
		let (backups, bus, auth, snapshot) = (Arc::clone(&self.backups), self.bus.clone(), Arc::clone(&self.auth), snapshot.to_owned());
		tokio::spawn(async move {
			match backups.upload_offsite(instance, &snapshot, &task).await {
				Ok(copy) => {
					bus.publish(backups_topic(instance), json!({ "instance_id": instance, "status": "uploaded", "offsite": copy }));
					task.finish(serde_json::to_value(&copy).unwrap_or_default());
				}
				Err(error) => {
					tracing::warn!(%error, instance, snapshot, "off-site copy failed");
					bus.publish(backups_topic(instance), json!({ "instance_id": instance, "status": "upload_failed", "error": error.to_string() }));
					if automatic && !matches!(error, CommonError::Cancelled) {
						let body = format!("Backup {} of server {instance} could not be copied off-site: {error}", short(&snapshot));
						if let Err(notice) = auth.notify_admins(FAILED_KIND, "Off-site backup failed", &body).await {
							tracing::warn!(error = %notice, "could not tell admins about a failed off-site copy");
						}
					}
					task.fail(error);
				}
			}
		});
		task_id
	}

	/// Copies an off-site backup back into the panel without restoring it.
	pub fn pull(&self, instance: InstanceId, snapshot: &str, owner: Option<UserId>) -> u64 {
		let task = self.tasks.create("backup_download", format!("Copy backup {} back from off-site", short(snapshot)), owner);
		let task_id = task.id();
		let (backups, bus, snapshot) = (Arc::clone(&self.backups), self.bus.clone(), snapshot.to_owned());
		tokio::spawn(async move {
			match backups.pull_offsite(instance, &snapshot, &task).await {
				Ok(info) => {
					bus.publish(backups_topic(instance), json!({ "instance_id": instance, "status": "finished", "snapshot": info }));
					task.finish(serde_json::to_value(&info).unwrap_or_default());
				}
				Err(error) => task.fail(error),
			}
		});
		task_id
	}
}

/// Restores an off-site backup under the same locks as a local restore.
pub async fn restore_offsite_now(
	instances: &InstanceManager,
	backups: &BackupStore,
	bus: &EventBus,
	task: &TaskHandle,
	instance_id: InstanceId,
	snapshot: &str,
	subpath: Option<String>,
) -> Result<()> {
	let outcome = {
		let _exclusive = backups.exclusive(instance_id).await;
		match instances.begin_operation(instance_id, Operation::Restore) {
			Ok(_operation) => {
				backups.restore_offsite(instance_id, snapshot, instances.instance_dir(instance_id), subpath, task).await
			}
			Err(error) => Err(error),
		}
	};
	match &outcome {
		Ok(()) => {
			bus.publish(backups_topic(instance_id), json!({ "instance_id": instance_id, "status": "restored", "snapshot": snapshot }));
			task.finish(json!({ "snapshot": snapshot }));
		}
		Err(error) => {
			tracing::error!(%error, instance = instance_id, "off-site restore failed");
			bus.publish(
				backups_topic(instance_id),
				json!({ "instance_id": instance_id, "status": "restore_failed", "error": error.to_string() }),
			);
			task.fail(error);
		}
	}
	outcome
}

fn short(snapshot: &str) -> &str {
	snapshot.get(..16).unwrap_or(snapshot)
}
