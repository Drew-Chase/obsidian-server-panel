use bytesize::ByteSize;
use obsidian_common::{CommonError, InstanceId, Result, UserId};
use sqlx::SqlitePool;

use crate::model::{BackupLimits, BackupUsage};
use crate::safe_restore::SAFETY_LABEL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
	Server,
	Owner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exceeded {
	Count(u32),
	Bytes(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Excess {
	pub scope: Scope,
	pub limit: Exceeded,
}

impl Excess {
	pub fn frees_with_count(self) -> bool {
		matches!(self.limit, Exceeded::Count(_))
	}

	fn describe(self) -> String {
		let whose = match self.scope {
			Scope::Server => "this server",
			Scope::Owner => "the server's owner",
		};
		match self.limit {
			Exceeded::Count(max) => format!("the limit of {max} {} for {whose}", plural(max)),
			Exceeded::Bytes(max) => format!("the {} backup storage limit for {whose}", ByteSize(max)),
		}
	}

	pub fn refused(self) -> CommonError {
		CommonError::Conflict(format!(
			"a new backup would go over {}. Delete older backups to make room",
			self.describe()
		))
	}

	pub fn nothing_to_remove(self) -> CommonError {
		CommonError::Conflict(format!(
			"a new backup would go over {}, and every older backup of this server is locked",
			self.describe()
		))
	}

	pub fn too_large(self) -> CommonError {
		CommonError::Conflict(format!("the new backup was removed because it went over {}", self.describe()))
	}
}

fn plural(count: u32) -> &'static str {
	if count == 1 { "backup" } else { "backups" }
}

/// The limits that apply to a server, with what the owner's other servers already use.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Applied {
	pub server: BackupLimits,
	pub owner: BackupLimits,
	pub elsewhere: BackupUsage,
}

impl Applied {
	/// `incoming` checks that one more backup fits; without it, that what is stored now is within the limits.
	pub fn excess(&self, server: BackupUsage, incoming: bool) -> Option<Excess> {
		let owner = BackupUsage {
			count: server.count + self.elsewhere.count,
			stored_bytes: server.stored_bytes + self.elsewhere.stored_bytes,
		};
		over(&self.server, server, incoming)
			.map(|limit| Excess { scope: Scope::Server, limit })
			.or_else(|| over(&self.owner, owner, incoming).map(|limit| Excess { scope: Scope::Owner, limit }))
	}
}

fn over(limits: &BackupLimits, usage: BackupUsage, incoming: bool) -> Option<Exceeded> {
	if let Some(max) = limits.max_count {
		let count = usage.count + u64::from(incoming);
		if count > u64::from(max) {
			return Some(Exceeded::Count(max));
		}
	}
	let max = limits.max_bytes?;
	let full = if incoming { usage.stored_bytes >= max } else { usage.stored_bytes > max };
	full.then_some(Exceeded::Bytes(max))
}

pub(crate) fn validate(limits: &BackupLimits) -> Result<()> {
	if limits.max_bytes.is_some_and(|bytes| bytes > i64::MAX as u64) {
		return Err(CommonError::Invalid("the backup storage limit is too large".into()));
	}
	Ok(())
}

pub(crate) async fn server_limits(pool: &SqlitePool, instance: InstanceId) -> Result<BackupLimits> {
	let row: Option<(Option<i64>, Option<i64>)> =
		sqlx::query_as("SELECT max_count, max_bytes FROM backup_limits WHERE instance_id = ?")
			.bind(instance)
			.fetch_optional(pool)
			.await?;
	Ok(row.map(limits_from).unwrap_or_default())
}

pub(crate) async fn user_limits(pool: &SqlitePool, user: UserId) -> Result<BackupLimits> {
	let row: Option<(Option<i64>, Option<i64>)> =
		sqlx::query_as("SELECT max_count, max_bytes FROM user_backup_limits WHERE user_id = ?")
			.bind(user)
			.fetch_optional(pool)
			.await?;
	Ok(row.map(limits_from).unwrap_or_default())
}

pub(crate) async fn save_server_limits(pool: &SqlitePool, instance: InstanceId, limits: &BackupLimits) -> Result<()> {
	if limits.is_unlimited() {
		sqlx::query("DELETE FROM backup_limits WHERE instance_id = ?").bind(instance).execute(pool).await?;
		return Ok(());
	}
	sqlx::query(
		"INSERT INTO backup_limits (instance_id, max_count, max_bytes) VALUES (?, ?, ?) \
		 ON CONFLICT (instance_id) DO UPDATE SET max_count = excluded.max_count, max_bytes = excluded.max_bytes",
	)
	.bind(instance)
	.bind(limits.max_count.map(i64::from))
	.bind(limits.max_bytes.map(|bytes| bytes as i64))
	.execute(pool)
	.await?;
	Ok(())
}

pub(crate) async fn save_user_limits(pool: &SqlitePool, user: UserId, limits: &BackupLimits) -> Result<()> {
	if limits.is_unlimited() {
		sqlx::query("DELETE FROM user_backup_limits WHERE user_id = ?").bind(user).execute(pool).await?;
		return Ok(());
	}
	sqlx::query(
		"INSERT INTO user_backup_limits (user_id, max_count, max_bytes) VALUES (?, ?, ?) \
		 ON CONFLICT (user_id) DO UPDATE SET max_count = excluded.max_count, max_bytes = excluded.max_bytes",
	)
	.bind(user)
	.bind(limits.max_count.map(i64::from))
	.bind(limits.max_bytes.map(|bytes| bytes as i64))
	.execute(pool)
	.await?;
	Ok(())
}

fn limits_from((max_count, max_bytes): (Option<i64>, Option<i64>)) -> BackupLimits {
	BackupLimits {
		max_count: max_count.map(|count| count.clamp(0, i64::from(u32::MAX)) as u32),
		max_bytes: max_bytes.map(|bytes| bytes.max(0) as u64),
	}
}

pub(crate) async fn owner_of(pool: &SqlitePool, instance: InstanceId) -> Result<UserId> {
	sqlx::query_scalar("SELECT owner_id FROM instances WHERE id = ?")
		.bind(instance)
		.fetch_optional(pool)
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("instance {instance}")))
}

pub(crate) async fn user_exists(pool: &SqlitePool, user: UserId) -> Result<()> {
	let found: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE id = ?").bind(user).fetch_optional(pool).await?;
	found.map(drop).ok_or_else(|| CommonError::NotFound(format!("user {user}")))
}

pub(crate) async fn owned_instances(pool: &SqlitePool, user: UserId) -> Result<Vec<InstanceId>> {
	Ok(sqlx::query_scalar("SELECT id FROM instances WHERE owner_id = ? ORDER BY id").bind(user).fetch_all(pool).await?)
}

/// Backups that count against a limit: every snapshot except the ones taken automatically before a restore.
pub(crate) async fn counted(pool: &SqlitePool, instance: InstanceId) -> Result<u64> {
	let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM backup_snapshots WHERE instance_id = ? AND label != ?")
		.bind(instance)
		.bind(SAFETY_LABEL)
		.fetch_one(pool)
		.await?;
	Ok(count.max(0) as u64)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn usage(count: u64, stored_bytes: u64) -> BackupUsage {
		BackupUsage { count, stored_bytes }
	}

	#[test]
	fn counts_leave_room_for_one_more() {
		let applied = Applied { server: BackupLimits { max_count: Some(3), max_bytes: None }, ..Applied::default() };
		assert_eq!(applied.excess(usage(2, 0), true), None);
		assert_eq!(applied.excess(usage(3, 0), true).map(|excess| excess.limit), Some(Exceeded::Count(3)));
		assert_eq!(applied.excess(usage(3, 0), false), None, "a full server is within its limit");
	}

	#[test]
	fn storage_must_have_room_before_and_fit_after() {
		let applied = Applied { server: BackupLimits { max_count: None, max_bytes: Some(100) }, ..Applied::default() };
		assert_eq!(applied.excess(usage(1, 99), true), None);
		assert!(applied.excess(usage(1, 100), true).is_some());
		assert_eq!(applied.excess(usage(1, 100), false), None);
		assert!(applied.excess(usage(1, 101), false).is_some());
	}

	#[test]
	fn owner_limits_add_the_other_servers() {
		let applied = Applied {
			server: BackupLimits::default(),
			owner: BackupLimits { max_count: Some(5), max_bytes: None },
			elsewhere: usage(4, 0),
		};
		assert_eq!(applied.excess(usage(0, 0), true), None);
		let excess = applied.excess(usage(1, 0), true).expect("over the owner's limit");
		assert_eq!(excess.scope, Scope::Owner);
		assert!(excess.refused().to_string().contains("5 backups for the server's owner"));
	}

	#[test]
	fn zero_allows_no_backups() {
		let applied = Applied { server: BackupLimits { max_count: Some(0), max_bytes: None }, ..Applied::default() };
		assert!(applied.excess(usage(0, 0), true).is_some());
	}
}
