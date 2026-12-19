use async_trait::async_trait;
use obsidian_common::{InstanceId, Result};

use crate::model::Step;

#[async_trait]
pub trait ActionExecutor: Send + Sync {
	async fn execute(&self, instance_id: InstanceId, schedule_name: &str, step: &Step) -> Result<()>;

	async fn is_running(&self, instance_id: InstanceId) -> Result<bool>;

	/// A suspended server's schedules are recorded as skipped instead of running.
	async fn is_suspended(&self, _instance_id: InstanceId) -> Result<bool> {
		Ok(false)
	}
}
