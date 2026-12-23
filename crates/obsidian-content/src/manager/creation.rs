use std::future::Future;

use obsidian_common::{CommonError, Result, TaskHandle, UserId};
use obsidian_instances::{CreateInstance, Instance, InstanceManager};
use serde_json::Value;

use super::ContentManager;

impl ContentManager {
	/// Runs a task that creates a server. Cancelling it removes the server again; any other failure
	/// leaves a tracked modpack install stopped, so it can be resumed or removed.
	pub(crate) async fn run_creation(&self, instances: &InstanceManager, task: &TaskHandle, work: impl Future<Output = Result<Value>>) {
		match task.cancellable(work).await {
			Ok(result) => task.finish(result),
			Err(error) => match (&error, task.created()) {
				(CommonError::Cancelled, Some(id)) => {
					if let Err(error) = instances.discard(id).await {
						tracing::warn!(%error, instance = id, "could not remove the server of a cancelled install");
						self.stop_tracking(id, &CommonError::Cancelled).await;
					}
					task.fail(error);
				}
				(_, Some(id)) => {
					self.stop_tracking(id, &error).await;
					task.fail_leaving(error, id);
				}
				(_, None) => task.fail(error),
			},
		}
	}

	pub(crate) async fn create_instance(
		&self,
		instances: &InstanceManager,
		request: CreateInstance,
		owner: UserId,
		task: &TaskHandle,
	) -> Result<Instance> {
		task.shield(async {
			let instance = instances.create(request, owner).await?;
			task.set_created(instance.id);
			Ok(instance)
		})
		.await
	}
}
