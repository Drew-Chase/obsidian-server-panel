use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use obsidian_activity::{Action as Activity, ActivityLog, Actor, NewActivity};
use obsidian_backups::{BackupStore, OverLimit, SnapshotInfo};
use obsidian_common::{CommonError, EventBus, InstanceId, Result, TaskHandle, TaskRegistry};
use obsidian_content::ContentManager;
use obsidian_databases::DatabaseManager;
use obsidian_instances::{InstanceManager, Operation};
use obsidian_runner::RunState;
use obsidian_scheduler::{Action, ActionExecutor, Step};
use serde_json::json;

use crate::offsite_jobs::OffsiteJobs;

pub const SCHEDULED_LABEL: &str = "scheduled";
pub const MANUAL_LABEL: &str = "manual";
pub(crate) fn backups_topic(instance: InstanceId) -> String {
	format!("instance.{instance}.backups")
}

pub struct ScheduleExecutor {
	instances: Arc<InstanceManager>,
	backups: Arc<BackupStore>,
	databases: Arc<DatabaseManager>,
	content: Arc<ContentManager>,
	tasks: TaskRegistry,
	bus: EventBus,
	activity: ActivityLog,
	offsite: Arc<OffsiteJobs>,
}

impl ScheduleExecutor {
	#[allow(clippy::too_many_arguments)]
	pub fn new(
		instances: Arc<InstanceManager>,
		backups: Arc<BackupStore>,
		databases: Arc<DatabaseManager>,
		content: Arc<ContentManager>,
		tasks: TaskRegistry,
		bus: EventBus,
		activity: ActivityLog,
		offsite: Arc<OffsiteJobs>,
	) -> Self {
		Self { instances, backups, databases, content, tasks, bus, activity, offsite }
	}

	async fn update_content(&self, instance: InstanceId) -> Result<()> {
		let mut failures = Vec::new();
		for update in self.content.updates(instance).await? {
			if let Err(error) = self.content.apply_update(instance, update.mod_id, &update.latest.id, None).await {
				failures.push(format!("{}: {error}", update.filename));
			}
		}
		if failures.is_empty() { Ok(()) } else { Err(CommonError::Other(failures.join("; "))) }
	}

	async fn run(&self, instance_id: InstanceId, step: &Step) -> Result<()> {
		match &step.action {
			Action::Backup => {
				let task = self.tasks.create("backup", format!("Scheduled backup of instance {instance_id}"), None);
				let snapshot =
					backup_now(&self.instances, &self.backups, &self.databases, &self.bus, &task, instance_id, SCHEDULED_LABEL).await?;
				self.offsite.after_backup(instance_id, &snapshot, None);
				Ok(())
			}
			Action::Restart { countdown_secs } => {
				warn_before_restart(&self.instances, instance_id, countdown_secs).await?;
				self.instances.restart(instance_id).await
			}
			Action::Command { line } => self.instances.send_command(instance_id, line).await,
			Action::Start => self.instances.start(instance_id).await,
			Action::Stop => self.instances.stop(instance_id).await,
			Action::UpdateContent => self.update_content(instance_id).await,
		}
	}
}

#[async_trait]
impl ActionExecutor for ScheduleExecutor {
	async fn execute(&self, instance_id: InstanceId, schedule_name: &str, step: &Step) -> Result<()> {
		self.run(instance_id, step).await?;
		let entry = NewActivity::new(instance_id, Actor::schedule(), activity_for(&step.action))
			.details(format!("Schedule: {schedule_name}"));
		let entry = match &step.action {
			Action::Command { line } => entry.target(line.clone()),
			_ => entry,
		};
		self.activity.record(entry);
		Ok(())
	}

	async fn is_running(&self, instance_id: InstanceId) -> Result<bool> {
		Ok(self.instances.status(instance_id).await?.state == RunState::Running)
	}

	async fn is_suspended(&self, instance_id: InstanceId) -> Result<bool> {
		Ok(self.instances.suspension(instance_id).await?.is_some())
	}
}

fn activity_for(action: &Action) -> Activity {
	match action {
		Action::Backup => Activity::BackupsCreate,
		Action::Restart { .. } => Activity::PowerRestart,
		Action::Command { .. } => Activity::ConsoleCommand,
		Action::Start => Activity::PowerStart,
		Action::Stop => Activity::PowerStop,
		Action::UpdateContent => Activity::ContentUpdate,
	}
}

pub async fn backup_now(
	instances: &InstanceManager,
	backups: &BackupStore,
	databases: &DatabaseManager,
	bus: &EventBus,
	task: &TaskHandle,
	instance_id: InstanceId,
	label: &str,
) -> Result<SnapshotInfo> {
	let outcome = {
		let _exclusive = backups.exclusive(instance_id).await;
		run_backup(instances, backups, databases, task, instance_id, label).await
	};
	match &outcome {
		Ok(info) => {
			bus.publish(backups_topic(instance_id), json!({ "instance_id": instance_id, "status": "finished", "snapshot": info }));
			task.finish(serde_json::to_value(info).unwrap_or_default());
		}
		Err(error) => {
			let cancelled = matches!(error, CommonError::Cancelled);
			if !cancelled {
				tracing::error!(%error, instance = instance_id, "backup failed");
			}
			let failure = json!({ "instance_id": instance_id, "status": "failed", "error": error.to_string(), "cancelled": cancelled });
			bus.publish(backups_topic(instance_id), failure);
			task.fail(error);
		}
	}
	outcome
}

pub async fn restore_now(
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
			Ok(_operation) => backups.restore(instance_id, snapshot, instances.instance_dir(instance_id), subpath, task).await,
			Err(error) => Err(error),
		}
	};
	match &outcome {
		Ok(()) => {
			bus.publish(backups_topic(instance_id), json!({ "instance_id": instance_id, "status": "restored", "snapshot": snapshot }));
			task.finish(json!({ "snapshot": snapshot }));
		}
		Err(error) => {
			tracing::error!(%error, instance = instance_id, "restore failed");
			bus.publish(backups_topic(instance_id), json!({ "instance_id": instance_id, "status": "restore_failed", "error": error.to_string() }));
			task.fail(error);
		}
	}
	outcome
}

pub async fn is_live(instances: &InstanceManager, instance_id: InstanceId) -> Result<bool> {
	Ok(!matches!(instances.status(instance_id).await?.state, RunState::Stopped | RunState::Crashed))
}

async fn run_backup(
	instances: &InstanceManager,
	backups: &BackupStore,
	databases: &DatabaseManager,
	task: &TaskHandle,
	instance_id: InstanceId,
	label: &str,
) -> Result<SnapshotInfo> {
	let _operation = instances.begin_operation(instance_id, Operation::Backup)?;
	let live = is_live(instances, instance_id).await?;
	let info = async {
		dump_databases(databases, task, instance_id).await?;
		if live {
			instances.pause_saves(instance_id).await?;
		}
		// Scheduled backups rotate like a ring, while someone asking for a backup is told why it cannot be taken.
		let over_limit = if label == SCHEDULED_LABEL { OverLimit::RemoveOldest } else { OverLimit::Refuse };
		backups.snapshot(instance_id, instances.instance_dir(instance_id), label, over_limit, task).await
	}
	.await;
	if live && let Err(error) = instances.resume_saves(instance_id).await {
		tracing::warn!(%error, instance = instance_id, "failed to re-enable world saves");
	}
	let info = info?;
	let retention = backups.policy(instance_id).await?.retention;
	if let Err(error) = backups.prune(instance_id, SCHEDULED_LABEL, &retention).await {
		tracing::warn!(%error, instance = instance_id, "backup retention pass failed");
	}
	Ok(info)
}

async fn warn_before_restart(instances: &InstanceManager, instance_id: InstanceId, countdown_secs: &[u32]) -> Result<()> {
	if !is_live(instances, instance_id).await? {
		return Ok(());
	}
	let mut stages = countdown_secs.to_vec();
	stages.sort_unstable_by(|a, b| b.cmp(a));
	stages.dedup();
	for (index, &seconds) in stages.iter().enumerate() {
		let next = stages.get(index + 1).copied().unwrap_or(0);
		let message = format!("say Server restarting in {}", countdown_label(seconds));
		instances.send_command(instance_id, &message).await?;
		tokio::time::sleep(Duration::from_secs(u64::from(seconds - next))).await;
	}
	Ok(())
}

fn countdown_label(seconds: u32) -> String {
	let (value, unit) = if seconds >= 60 && seconds.is_multiple_of(60) { (seconds / 60, "minute") } else { (seconds, "second") };
	if value == 1 { format!("{value} {unit}") } else { format!("{value} {unit}s") }
}

async fn dump_databases(databases: &DatabaseManager, task: &TaskHandle, instance_id: InstanceId) -> Result<()> {
	task.progress(0.0, "Dumping databases");
	match task.cancellable(databases.dump_all(instance_id)).await {
		Ok(skipped) if skipped.is_empty() => {}
		Ok(skipped) => tracing::warn!(instance = instance_id, skipped = ?skipped, "databases left out of a backup"),
		Err(CommonError::Cancelled) => return Err(CommonError::Cancelled),
		Err(error) => tracing::warn!(%error, instance = instance_id, "databases left out of a backup"),
	}
	Ok(())
}
