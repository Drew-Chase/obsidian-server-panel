use std::fs;
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, EventBus, Paths, Result, TaskHandle, TaskRegistry};
use obsidian_db::Db;

use crate::model::{BackupLimits, OverLimit, RetentionPolicy};
use crate::store::BackupStore;

struct Fixture {
	_dir: tempfile::TempDir,
	paths: Paths,
	db: Db,
	store: BackupStore,
	source: PathBuf,
	task: TaskHandle,
}

async fn fixture(instances: &[i64]) -> Result<Fixture> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path().join("data"))?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	for id in instances {
		sqlx::query(
			"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (?, 1, 'test', 'vanilla', '1.21.4', '')",
		)
		.bind(id)
		.execute(db.pool())
		.await?;
	}
	let source = dir.path().join("server");
	fs::create_dir_all(&source)?;
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;
	Ok(Fixture { _dir: dir, paths, db, store, source, task })
}

fn world(source: &Path, seed: &str, len: usize) {
	let mut bytes = vec![0; len];
	blake3::Hasher::new().update(seed.as_bytes()).finalize_xof().fill(&mut bytes);
	fs::write(source.join("level.dat"), bytes).unwrap();
}

impl Fixture {
	async fn backup(&self, instance: i64, label: &str, mode: OverLimit) -> Result<String> {
		Ok(self.store.snapshot(instance, self.source.clone(), label, mode, &self.task).await?.id)
	}

	async fn ids(&self, instance: i64) -> Vec<String> {
		let mut ids: Vec<String> = self.store.list(instance).await.unwrap().into_iter().map(|snapshot| snapshot.id).collect();
		ids.reverse();
		ids
	}
}

fn is_conflict(outcome: Result<impl Sized>) -> bool {
	matches!(outcome, Err(CommonError::Conflict(_)))
}

#[tokio::test]
async fn locked_backups_survive_deletion_retention_and_a_lost_index() -> Result<()> {
	let f = fixture(&[1]).await?;
	world(&f.source, "a", 4000);
	let old = f.backup(1, "scheduled", OverLimit::Refuse).await?;
	world(&f.source, "b", 4000);
	f.backup(1, "scheduled", OverLimit::Refuse).await?;

	assert!(f.store.set_locked(1, &old, true).await?.locked);
	assert!(is_conflict(f.store.delete(1, &old).await), "a locked backup cannot be deleted");
	let keep_one = RetentionPolicy { keep_hourly: 0, keep_daily: 0, keep_weekly: 0, keep_monthly: 1 };
	assert!(f.store.prune(1, "scheduled", &keep_one).await?.removed.is_empty(), "retention leaves it alone");
	assert_eq!(f.store.stats(1).await?.locked, 1);

	sqlx::query("UPDATE backup_snapshots SET locked = 0").execute(f.db.pool()).await?;
	let reopened = BackupStore::open(&f.paths.backups_dir, f.db.clone()).await?;
	let listed = reopened.list(1).await?;
	assert!(listed.iter().any(|snapshot| snapshot.id == old && snapshot.locked), "the lock file wins over the index");

	f.store.set_locked(1, &old, false).await?;
	f.store.delete(1, &old).await?;
	let snapshots = f.paths.backups_dir.join("1").join("snapshots");
	assert!(!snapshots.join(format!("{old}.locked")).exists());
	assert!(matches!(f.store.set_locked(1, &old, true).await, Err(CommonError::NotFound(_))));
	Ok(())
}

#[tokio::test]
async fn count_limits_refuse_or_remove_the_oldest_unlocked() -> Result<()> {
	let f = fixture(&[1]).await?;
	world(&f.source, "a", 2000);
	f.store.set_server_limits(1, &BackupLimits { max_count: Some(2), max_bytes: None }).await?;
	let first = f.backup(1, "manual", OverLimit::Refuse).await?;
	let second = f.backup(1, "manual", OverLimit::Refuse).await?;
	assert!(is_conflict(f.store.check_room(1).await));
	assert!(is_conflict(f.backup(1, "manual", OverLimit::Refuse).await));
	assert_eq!(f.ids(1).await, [first.clone(), second.clone()], "a refused backup leaves nothing behind");

	f.store.set_locked(1, &first, true).await?;
	let third = f.backup(1, "scheduled", OverLimit::RemoveOldest).await?;
	assert_eq!(f.ids(1).await, [first.clone(), third.clone()], "the oldest unlocked backup made room");

	f.store.set_locked(1, &third, true).await?;
	assert!(is_conflict(f.backup(1, "scheduled", OverLimit::RemoveOldest).await));
	assert_eq!(f.ids(1).await, [first, third], "nothing is removed when every backup is locked");

	let quota = f.store.quota(1).await?;
	assert_eq!(quota.server_usage.count, 2);
	f.store.set_server_limits(1, &BackupLimits::default()).await?;
	f.backup(1, "manual", OverLimit::Refuse).await?;
	Ok(())
}

#[tokio::test]
async fn storage_limits_keep_what_fits_and_drop_what_never_can() -> Result<()> {
	let f = fixture(&[1]).await?;
	world(&f.source, "a", 64 * 1024);
	let first = f.backup(1, "scheduled", OverLimit::Refuse).await?;
	let one = f.store.quota(1).await?.server_usage.stored_bytes;
	let limit = one * 3 / 2;
	f.store.set_server_limits(1, &BackupLimits { max_count: None, max_bytes: Some(limit) }).await?;

	world(&f.source, "b", 64 * 1024);
	assert!(is_conflict(f.backup(1, "manual", OverLimit::Refuse).await), "a manual backup over the limit is removed");
	assert_eq!(f.ids(1).await, [first.as_str()]);

	let second = f.backup(1, "scheduled", OverLimit::RemoveOldest).await?;
	assert_eq!(f.ids(1).await, [second.as_str()], "the older backup made room for the new one");
	assert!(f.store.quota(1).await?.server_usage.stored_bytes <= limit);

	world(&f.source, "c", 256 * 1024);
	assert!(is_conflict(f.backup(1, "scheduled", OverLimit::RemoveOldest).await));
	assert_eq!(f.ids(1).await, [second], "a backup that can never fit costs no older backup");
	Ok(())
}

#[tokio::test]
async fn owner_limits_cover_every_server_they_own() -> Result<()> {
	let f = fixture(&[1, 2]).await?;
	world(&f.source, "a", 2000);
	f.store.set_user_limits(1, &BackupLimits { max_count: Some(1), max_bytes: None }).await?;
	f.backup(1, "manual", OverLimit::Refuse).await?;
	let refused = f.backup(2, "manual", OverLimit::Refuse).await.unwrap_err();
	assert!(refused.to_string().contains("owner"), "{refused}");
	assert!(is_conflict(f.backup(2, "scheduled", OverLimit::RemoveOldest).await), "other servers are never touched");
	assert_eq!(f.ids(1).await.len(), 1);

	let quota = f.store.user_quota(1).await?;
	assert_eq!(quota.limits.max_count, Some(1));
	assert_eq!(quota.usage.count, 1);
	assert_eq!(f.store.quota(2).await?.owner_usage.map(|usage| usage.count), Some(1));
	assert!(f.store.user_quota(99).await.is_err());
	Ok(())
}

#[tokio::test]
async fn a_damaged_locked_backup_can_still_be_deleted() -> Result<()> {
	let f = fixture(&[1]).await?;
	world(&f.source, "a", 2000);
	let id = f.backup(1, "manual", OverLimit::Refuse).await?;
	f.store.set_locked(1, &id, true).await?;
	sqlx::query("DELETE FROM backup_snapshots").execute(f.db.pool()).await?;
	let snapshots = f.paths.backups_dir.join("1").join("snapshots");
	fs::write(snapshots.join(format!("{id}.json")), b"{ truncated")?;

	let reopened = BackupStore::open(&f.paths.backups_dir, f.db.clone()).await?;
	assert!(reopened.list(1).await?.iter().any(|snapshot| snapshot.id == id && snapshot.damaged));
	reopened.delete(1, &id).await?;
	assert!(reopened.list(1).await?.is_empty());
	assert!(!snapshots.join(format!("{id}.locked")).exists());
	Ok(())
}
