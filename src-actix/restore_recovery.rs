use obsidian_common::{InstanceId, Result};
use obsidian_instances::{Operation, OperationLock};
use serde_json::json;

use crate::state::AppState;

/// Finishes restores that the last shutdown cut off. Each server is held before this returns, so nothing can start it early.
pub async fn resume_interrupted(state: &AppState) {
	let interrupted = match state.backups.interrupted_restores().await {
		Ok(interrupted) => interrupted,
		Err(error) => {
			tracing::error!(%error, "could not look for interrupted restores");
			return;
		}
	};
	for id in interrupted {
		match state.instances.begin_operation(id, Operation::Restore) {
			Ok(lock) => {
				actix_web::rt::spawn(resume(state.clone(), id, lock));
			}
			Err(error) => tracing::error!(%error, instance = id, "an interrupted restore could not be resumed"),
		}
	}
}

async fn resume(state: AppState, id: InstanceId, lock: OperationLock) {
	let Ok(instance) = state.instances.get(id).await else {
		return;
	};
	let task = state.tasks.create("backup_restore", format!("Finishing the interrupted restore of {}", instance.name), Some(instance.owner_id));
	let outcome: Result<()> = state.backups.resume_restore(id, instance.directory, &task).await;
	drop(lock);
	match outcome {
		Ok(()) => {
			tracing::info!(instance = id, "finished an interrupted restore");
			task.finish(json!({ "instance_id": id }));
		}
		Err(error) => {
			tracing::error!(%error, instance = id, "an interrupted restore failed");
			task.fail(error);
			return;
		}
	}
	if instance.auto_start
		&& let Err(error) = state.instances.start(id).await
	{
		tracing::error!(%error, instance = id, "auto-start after a restore failed");
	}
}
