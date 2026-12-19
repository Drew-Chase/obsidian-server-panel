use std::collections::HashSet;

use obsidian_common::{InstanceId, Result, UserId};

use super::{BackupStore, blocking};
use crate::chunks::dir_size;
use crate::model::{BackupLimits, BackupQuota, BackupUsage, OverLimit, SnapshotInfo, UserBackupQuota};
use crate::quota::{self, Applied, Excess};
use crate::safe_restore::SAFETY_LABEL;
use crate::{index, manifest};

impl BackupStore {
	pub async fn quota(&self, instance: InstanceId) -> Result<BackupQuota> {
		let pool = self.db.pool();
		let owner_id = quota::owner_of(pool, instance).await?;
		let owner = quota::user_limits(pool, owner_id).await?;
		let owner_usage = if owner.is_unlimited() { None } else { Some(self.user_usage(owner_id, None).await?) };
		Ok(BackupQuota {
			server: quota::server_limits(pool, instance).await?,
			server_usage: self.usage(instance).await?,
			owner_id,
			owner,
			owner_usage,
		})
	}

	pub async fn set_server_limits(&self, instance: InstanceId, limits: &BackupLimits) -> Result<BackupQuota> {
		quota::validate(limits)?;
		quota::owner_of(self.db.pool(), instance).await?;
		quota::save_server_limits(self.db.pool(), instance, limits).await?;
		self.quota(instance).await
	}

	pub async fn user_quota(&self, user: UserId) -> Result<UserBackupQuota> {
		quota::user_exists(self.db.pool(), user).await?;
		Ok(UserBackupQuota {
			limits: quota::user_limits(self.db.pool(), user).await?,
			usage: self.user_usage(user, None).await?,
		})
	}

	pub async fn set_user_limits(&self, user: UserId, limits: &BackupLimits) -> Result<UserBackupQuota> {
		quota::validate(limits)?;
		quota::user_exists(self.db.pool(), user).await?;
		quota::save_user_limits(self.db.pool(), user, limits).await?;
		self.user_quota(user).await
	}

	/// Fails when a new backup of `instance` would go over a limit, so a manual backup is refused before it starts.
	pub async fn check_room(&self, instance: InstanceId) -> Result<()> {
		self.make_room(instance, OverLimit::Refuse, None).await
	}

	/// Brings the backups of `instance` within its limits. Before a snapshot (`created` is `None`) it leaves room for
	/// one more; after one it checks that what is stored fits, and never removes the snapshot just created. Older
	/// backups are removed only when that is enough to fit, so a backup that can never fit costs nothing.
	pub(crate) async fn make_room(&self, instance: InstanceId, mode: OverLimit, created: Option<&str>) -> Result<()> {
		let Some(applied) = self.applied(instance).await? else {
			return Ok(());
		};
		let incoming = created.is_none();
		let usage = self.usage(instance).await?;
		let Some(mut excess) = applied.excess(usage, incoming) else {
			return Ok(());
		};
		let give_up = |excess: Excess| if incoming { excess.nothing_to_remove() } else { excess.too_large() };
		if mode == OverLimit::Refuse {
			return Err(if incoming { excess.refused() } else { excess.too_large() });
		}
		let snapshots = index::list(self.db.pool(), instance).await?;
		let (kept, mut removable): (Vec<&SnapshotInfo>, Vec<&SnapshotInfo>) =
			snapshots.iter().rev().partition(|snapshot| snapshot.locked || Some(snapshot.id.as_str()) == created);
		let floor = BackupUsage {
			count: kept.iter().filter(|snapshot| snapshot.label != SAFETY_LABEL).count() as u64,
			stored_bytes: self.kept_bytes(instance, &kept, usage.stored_bytes).await?,
		};
		if let Some(excess) = applied.excess(floor, incoming) {
			return Err(give_up(excess));
		}
		loop {
			let Some(position) = removable
				.iter()
				.position(|snapshot| !(excess.frees_with_count() && snapshot.label == SAFETY_LABEL))
			else {
				return Err(give_up(excess));
			};
			let oldest = removable.remove(position);
			tracing::info!(instance, snapshot = %oldest.id, "removing the oldest backup to stay within the backup limits");
			self.delete(instance, &oldest.id).await?;
			match applied.excess(self.usage(instance).await?, incoming) {
				Some(next) => excess = next,
				None => return Ok(()),
			}
		}
	}

	// What the backups would take if every removable snapshot were gone. A damaged manifest stops cleanup from freeing
	// chunks, so then nothing can be freed.
	async fn kept_bytes(&self, instance: InstanceId, kept: &[&SnapshotInfo], current: u64) -> Result<u64> {
		if self.damaged().get(&instance).is_some_and(|damaged| !damaged.is_empty()) {
			return Ok(current);
		}
		let ids: Vec<String> = kept.iter().map(|snapshot| snapshot.id.clone()).collect();
		let repo = self.repo(instance).await;
		blocking(move || {
			let mut chunks = HashSet::new();
			let mut bytes = 0;
			for id in &ids {
				bytes += manifest::file_len(&repo.snapshots, id);
				chunks.extend(manifest::read(&repo.snapshots, id)?.entries.into_iter().flat_map(|entry| entry.chunks));
			}
			Ok(bytes + repo.chunks.size_of(&chunks))
		})
		.await
	}

	async fn applied(&self, instance: InstanceId) -> Result<Option<Applied>> {
		let pool = self.db.pool();
		let server = quota::server_limits(pool, instance).await?;
		let owner_id = quota::owner_of(pool, instance).await?;
		let owner = quota::user_limits(pool, owner_id).await?;
		if server.is_unlimited() && owner.is_unlimited() {
			return Ok(None);
		}
		let elsewhere =
			if owner.is_unlimited() { BackupUsage::default() } else { self.user_usage(owner_id, Some(instance)).await? };
		Ok(Some(Applied { server, owner, elsewhere }))
	}

	async fn usage(&self, instance: InstanceId) -> Result<BackupUsage> {
		Ok(BackupUsage {
			count: quota::counted(self.db.pool(), instance).await?,
			stored_bytes: self.stored_bytes(instance).await?,
		})
	}

	async fn user_usage(&self, user: UserId, except: Option<InstanceId>) -> Result<BackupUsage> {
		let mut total = BackupUsage::default();
		for instance in quota::owned_instances(self.db.pool(), user).await? {
			if Some(instance) == except {
				continue;
			}
			let usage = self.usage(instance).await?;
			total.count += usage.count;
			total.stored_bytes += usage.stored_bytes;
		}
		Ok(total)
	}

	pub(crate) async fn stored_bytes(&self, instance: InstanceId) -> Result<u64> {
		let repo = self.repo(instance).await;
		blocking(move || Ok(repo.chunks.size() + dir_size(&repo.snapshots))).await
	}
}
