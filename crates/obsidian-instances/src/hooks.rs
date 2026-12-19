use async_trait::async_trait;
use obsidian_common::{InstanceId, Result};

use crate::model::Instance;

#[async_trait]
pub trait PreStartHook: Send + Sync {
	async fn before_start(&self, id: InstanceId) -> Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashOutcome {
	Restarting { attempt: usize, limit: usize },
	GaveUp { crashes: usize },
}

#[async_trait]
pub trait CrashHook: Send + Sync {
	async fn crashed(&self, instance: &Instance, outcome: CrashOutcome);
}

/// Runs once a deletion has the server to itself, before its record and files go.
#[async_trait]
pub trait DeleteHook: Send + Sync {
	async fn before_delete(&self, instance: &Instance);
}
