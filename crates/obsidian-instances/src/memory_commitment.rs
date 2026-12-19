use obsidian_common::{InstanceId, Result};

use crate::manager::InstanceManager;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryCommitment {
	pub count: usize,
	pub total_mb: u64,
}

impl InstanceManager {
	/// Heap that servers other than `exclude` claim: the ones running now and the ones that start with the panel.
	pub async fn memory_commitment(&self, exclude: Option<InstanceId>) -> Result<MemoryCommitment> {
		let rows: Vec<(InstanceId, i64, bool)> = sqlx::query_as("SELECT id, memory_max, auto_start FROM instances")
			.fetch_all(self.db.pool())
			.await?;
		Ok(rows
			.into_iter()
			.filter(|(id, _, auto_start)| Some(*id) != exclude && (*auto_start || self.is_active_instance(*id)))
			.fold(MemoryCommitment::default(), |sum, (_, memory_max, _)| MemoryCommitment {
				count: sum.count + 1,
				total_mb: sum.total_mb + memory_max.max(0) as u64,
			}))
	}
}
