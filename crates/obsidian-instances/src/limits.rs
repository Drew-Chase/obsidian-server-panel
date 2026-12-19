//! Memory and disk limits. The panel-wide memory limit comes from `OBSIDIAN_MEMORY_LIMIT_MB` (a hosted account's
//! heap budget); administrators can add limits per user and per server. Memory is counted as maximum heap: a single
//! server may not ask for more than its limits, and servers that run, or start with the panel, may not add up to
//! more. Disk limits are enforced by `obsidian_common::quota`; this module lists them.

use std::path::PathBuf;

use obsidian_common::{CommonError, InstanceId, Result, UserId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::manager::InstanceManager;
use crate::model::Instance;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ResourceLimits {
	/// The largest maximum heap, in megabytes. `null` for no limit.
	pub memory_limit_mb: Option<u32>,
	/// Gigabytes the folders may hold, backups included. `null` for no limit.
	pub disk_limit_gb: Option<u32>,
}

/// A disk limit and the servers it covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskLimit {
	/// Names the limit in refusals, such as "the server Survival".
	pub label: String,
	pub limit_gb: u32,
	pub servers: Vec<(InstanceId, PathBuf)>,
}

/// A heap someone wants a server to have, and whether it counts against the totals now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeapRequest {
	pub instance: Option<InstanceId>,
	pub owner: UserId,
	pub memory_max_mb: u32,
	pub server_limit_mb: Option<u32>,
	/// Running or starting with the panel.
	pub committed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Counted {
	/// Servers running now, for a start.
	Running,
	/// Servers running now or starting with the panel, for a change of settings.
	Committed,
}

const MAX_LIMIT: u32 = 16 * 1024 * 1024;

pub(crate) fn validate(limits: ResourceLimits) -> Result<ResourceLimits> {
	for (value, what) in [(limits.memory_limit_mb, "memory limit"), (limits.disk_limit_gb, "disk limit")] {
		if value.is_some_and(|value| value == 0 || value > MAX_LIMIT) {
			return Err(CommonError::Invalid(format!("the {what} must be between 1 and {MAX_LIMIT}, or empty for none")));
		}
	}
	Ok(limits)
}

fn tightest(limits: &[(Option<u32>, &'static str)]) -> Option<(u32, &'static str)> {
	limits.iter().filter_map(|(limit, scope)| limit.map(|limit| (limit, *scope))).min_by_key(|(limit, _)| *limit)
}

impl InstanceManager {
	/// The panel-wide heap budget. Set once at boot.
	pub fn set_memory_limit(&self, limit_mb: u32) {
		let _ = self.memory_limit.set(limit_mb);
	}

	pub fn memory_limit(&self) -> Option<u32> {
		self.memory_limit.get().copied()
	}

	pub async fn user_limits(&self, user: UserId) -> Result<ResourceLimits> {
		let (memory, disk): (Option<i64>, Option<i64>) = sqlx::query_as("SELECT memory_limit_mb, disk_limit_gb FROM users WHERE id = ?")
			.bind(user)
			.fetch_optional(self.db.pool())
			.await?
			.ok_or_else(|| CommonError::NotFound(format!("user {user}")))?;
		Ok(ResourceLimits {
			memory_limit_mb: memory.and_then(|mb| u32::try_from(mb).ok()),
			disk_limit_gb: disk.and_then(|gb| u32::try_from(gb).ok()),
		})
	}

	/// Sets the limits that cover every server a user owns. They apply from each server's next start or settings change.
	pub async fn set_user_limits(&self, user: UserId, limits: ResourceLimits) -> Result<ResourceLimits> {
		let limits = validate(limits)?;
		let updated = sqlx::query("UPDATE users SET memory_limit_mb = ?, disk_limit_gb = ? WHERE id = ?")
			.bind(limits.memory_limit_mb.map(i64::from))
			.bind(limits.disk_limit_gb.map(i64::from))
			.bind(user)
			.execute(self.db.pool())
			.await?
			.rows_affected();
		if updated == 0 {
			return Err(CommonError::NotFound(format!("user {user}")));
		}
		Ok(limits)
	}

	/// Sets an administrator's limits on one server. They apply from its next start or settings change.
	pub async fn set_limits(&self, id: InstanceId, limits: ResourceLimits) -> Result<Instance> {
		let limits = validate(limits)?;
		let updated = sqlx::query("UPDATE instances SET memory_limit_mb = ?, disk_limit_gb = ?, updated_at = unixepoch() WHERE id = ?")
			.bind(limits.memory_limit_mb.map(i64::from))
			.bind(limits.disk_limit_gb.map(i64::from))
			.bind(id)
			.execute(self.db.pool())
			.await?
			.rows_affected();
		if updated == 0 {
			return Err(CommonError::NotFound(format!("instance {id}")));
		}
		self.get(id).await
	}

	/// The most heap a new server of `owner` may get, when anything limits it.
	pub async fn heap_ceiling(&self, owner: UserId) -> Result<Option<u32>> {
		let user = self.user_limits(owner).await?.memory_limit_mb;
		Ok(tightest(&[(self.memory_limit(), "panel"), (user, "user")]).map(|(limit, _)| limit))
	}

	/// Refuses a heap above the server's limits, or one that would take the running or committed servers past the
	/// panel's or the owner's limit.
	pub(crate) async fn check_heap(&self, request: HeapRequest, counted: Counted) -> Result<()> {
		let user = self.user_limits(request.owner).await?.memory_limit_mb;
		let panel = self.memory_limit();
		let single = [(request.server_limit_mb, "this server's"), (user, "its owner's"), (panel, "this panel's")];
		if let Some((limit, scope)) = tightest(&single).filter(|(limit, _)| request.memory_max_mb > *limit) {
			return Err(CommonError::Invalid(format!(
				"a maximum memory of {} MB is above {scope} memory limit of {limit} MB",
				request.memory_max_mb
			)));
		}
		if !request.committed || (panel.is_none() && user.is_none()) {
			return Ok(());
		}
		let others = self.heap_in_use(request.instance, counted).await?;
		let wanted = u64::from(request.memory_max_mb);
		let owners: u64 = others.iter().filter(|(owner, _)| *owner == request.owner).map(|(_, mb)| mb).sum();
		let everyone: u64 = others.iter().map(|(_, mb)| mb).sum();
		let what = match counted {
			Counted::Running => "the servers running now",
			Counted::Committed => "the servers that run now or start with the panel",
		};
		for (limit, used, scope) in [(user, owners, "its owner's"), (panel, everyone, "this panel's")] {
			if let Some(limit) = limit.filter(|limit| used + wanted > u64::from(*limit)) {
				return Err(CommonError::Conflict(format!(
					"{what} already use {used} MB of {scope} {limit} MB memory limit, so this server's {wanted} MB does not fit. \
					 Stop another server or lower its maximum memory"
				)));
			}
		}
		Ok(())
	}

	async fn heap_in_use(&self, exclude: Option<InstanceId>, counted: Counted) -> Result<Vec<(UserId, u64)>> {
		let rows: Vec<(InstanceId, UserId, i64, bool)> = sqlx::query_as("SELECT id, owner_id, memory_max, auto_start FROM instances WHERE loader != 'bedrock'")
			.fetch_all(self.db.pool())
			.await?;
		Ok(rows
			.into_iter()
			.filter(|(id, _, _, auto_start)| {
				Some(*id) != exclude && (self.is_active_instance(*id) || (counted == Counted::Committed && *auto_start))
			})
			.map(|(_, owner, memory_max, _)| (owner, memory_max.max(0) as u64))
			.collect())
	}

	/// Every per-user and per-server disk limit, with the servers each covers.
	pub async fn disk_limits(&self) -> Result<Vec<DiskLimit>> {
		let servers: Vec<(InstanceId, String, String, Option<i64>, UserId)> =
			sqlx::query_as("SELECT id, name, directory, disk_limit_gb, owner_id FROM instances ORDER BY id").fetch_all(self.db.pool()).await?;
		let users: Vec<(UserId, String, i64)> =
			sqlx::query_as("SELECT id, username, disk_limit_gb FROM users WHERE disk_limit_gb IS NOT NULL ORDER BY id").fetch_all(self.db.pool()).await?;
		let mut limits = Vec::new();
		for (user, username, limit) in users {
			let Ok(limit_gb) = u32::try_from(limit) else { continue };
			let owned = servers.iter().filter(|server| server.4 == user).map(|server| (server.0, PathBuf::from(&server.2))).collect();
			limits.push(DiskLimit { label: format!("{username}'s servers"), limit_gb, servers: owned });
		}
		for (id, name, directory, limit, _) in &servers {
			let Some(limit_gb) = limit.and_then(|limit| u32::try_from(limit).ok()) else { continue };
			limits.push(DiskLimit { label: format!("the server {name}"), limit_gb, servers: vec![(*id, PathBuf::from(directory))] });
		}
		Ok(limits)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_lowest_limit_wins() {
		assert_eq!(tightest(&[(Some(4096), "panel"), (Some(2048), "user"), (None, "server")]), Some((2048, "user")));
		assert_eq!(tightest(&[(None, "panel")]), None);
	}

	#[test]
	fn limits_must_be_positive() {
		assert!(validate(ResourceLimits { memory_limit_mb: Some(0), disk_limit_gb: None }).is_err());
		assert!(validate(ResourceLimits { memory_limit_mb: Some(2048), disk_limit_gb: Some(20) }).is_ok());
		assert!(validate(ResourceLimits::default()).is_ok());
	}
}
