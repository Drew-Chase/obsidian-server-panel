use std::fs;

use chrono::{DateTime, Utc};
use obsidian_common::{EventBus, Paths, Result, TaskRegistry};
use obsidian_db::Db;

use crate::chunks::ChunkStore;
use crate::manifest;
use crate::model::{BackupPolicy, OverLimit, RetentionPolicy, ServerRecord, SnapshotInfo};
use crate::store::BackupStore;
use crate::{restore, retention, snapshot};

fn snapshot_at(id: &str, created_at: &str) -> SnapshotInfo {
	SnapshotInfo {
		id: id.to_owned(),
		label: String::new(),
		file_count: 0,
		size_bytes: 0,
		created_at: created_at.parse::<DateTime<Utc>>().expect("valid timestamp"),
		damaged: false,
		locked: false,
	}
}

#[test]
fn snapshot_deduplicates_and_restores() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let source = dir.path().join("source");
	let repo = dir.path().join("repo");
	fs::create_dir_all(source.join("world"))?;
	fs::create_dir_all(source.join("empty"))?;
	let payload: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
	fs::write(source.join("world/region.mca"), &payload)?;
	fs::write(source.join("world/copy.mca"), &payload)?;
	fs::write(source.join("notes.log"), b"excluded")?;

	let chunks = ChunkStore::new(repo.join("chunks"));
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
	let built = snapshot::build(&source, &chunks, vec!["*.log".to_owned()], "20260101000000-00000001".into(), "test", &task)?;
	assert_eq!(built.file_count, 2);
	assert!(chunks.size() < payload.len() as u64 * 3 / 2, "duplicate file must not be stored twice");
	manifest::write(&repo.join("snapshots"), &built)?;

	let children = restore::children(&built, "world");
	assert_eq!(children.len(), 2);

	let target = dir.path().join("restored");
	restore::restore(&built, &chunks, &target, None, &task)?;
	assert_eq!(fs::read(target.join("world/region.mca"))?, payload);
	assert_eq!(fs::read(target.join("world/copy.mca"))?, payload);
	assert!(!target.join("notes.log").exists());
	assert!(target.join("empty").is_dir());

	fs::write(target.join("world/stale.mca"), b"newer")?;
	fs::write(target.join("notes.log"), b"kept")?;
	fs::create_dir_all(target.join("fresh"))?;
	fs::write(target.join("fresh/new.dat"), b"newer")?;
	restore::restore(&built, &chunks, &target, None, &task)?;
	assert!(!target.join("world/stale.mca").exists(), "files missing from the snapshot are removed");
	assert!(!target.join("fresh").exists());
	assert!(target.join("notes.log").exists(), "excluded files are left alone");
	Ok(())
}

#[test]
fn retention_keeps_newest_per_bucket() {
	let snapshots = vec![
		snapshot_at("a", "2026-03-01T10:00:00Z"),
		snapshot_at("b", "2026-03-01T09:00:00Z"),
		snapshot_at("c", "2026-02-28T12:00:00Z"),
		snapshot_at("d", "2026-02-20T12:00:00Z"),
	];
	let daily = RetentionPolicy { keep_hourly: 0, keep_daily: 2, keep_weekly: 0, keep_monthly: 0 };
	assert_eq!(retention::expired(&snapshots, &daily), vec!["b", "d"]);

	let monthly = RetentionPolicy { keep_hourly: 0, keep_daily: 0, keep_weekly: 0, keep_monthly: 1 };
	assert_eq!(retention::expired(&snapshots, &monthly), vec!["b", "c", "d"]);

	let disabled = RetentionPolicy { keep_hourly: 0, keep_daily: 0, keep_weekly: 0, keep_monthly: 0 };
	assert!(retention::expired(&snapshots, &disabled).is_empty());
}

#[tokio::test]
async fn store_round_trips_through_database() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path())?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')")
		.execute(db.pool())
		.await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
		 VALUES (1, 1, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.execute(db.pool())
	.await?;

	let source = dir.path().join("server");
	fs::create_dir_all(&source)?;
	fs::write(source.join("level.dat"), vec![7u8; 5000])?;
	fs::write(source.join("debug.log"), b"excluded")?;
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);

	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;
	let policy = BackupPolicy {
		retention: RetentionPolicy { keep_hourly: 0, keep_daily: 1, keep_weekly: 0, keep_monthly: 0 },
		excludes: vec!["*.log".to_owned()],
	};
	store.set_policy(1, &policy).await?;
	store.snapshot(1, source.clone(), "scheduled", OverLimit::Refuse, &task).await?;
	fs::write(source.join("level.dat"), vec![8u8; 5000])?;
	let newest = store.snapshot(1, source.clone(), "scheduled", OverLimit::Refuse, &task).await?;
	assert_eq!(store.list(1).await?.len(), 2);

	let manual = store.snapshot(1, source.clone(), "manual", OverLimit::Refuse, &task).await?;
	let report = store.prune(1, "scheduled", &store.policy(1).await?.retention).await?;
	assert_eq!(report.removed.len(), 1);
	assert_eq!(store.list(1).await?.len(), 2);
	store.delete(1, &manual.id).await?;
	assert_eq!(store.list(1).await?.len(), 1);

	let target = dir.path().join("restored");
	store.restore(1, &newest.id, target.clone(), None, &task).await?;
	assert_eq!(fs::read(target.join("level.dat"))?, vec![8u8; 5000]);
	assert!(!target.join("debug.log").exists());

	let stats = store.stats(1).await?;
	assert_eq!(stats.snapshots, 2, "the restored snapshot and the one taken before restoring");
	assert!(stats.stored_bytes > 0);

	sqlx::query("DELETE FROM backup_snapshots WHERE id = ?")
		.bind(&newest.id)
		.execute(db.pool())
		.await?;
	BackupStore::open(&paths.backups_dir, db.clone()).await?;
	assert_eq!(store.list(1).await?.len(), 2, "reconcile re-indexes manifests that are on disk");

	let snapshots = paths.backups_dir.join("1").join("snapshots");
	fs::write(snapshots.join("20260102030405-00000001.json"), b"{ truncated")?;
	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;
	let listed = store.list(1).await?;
	assert_eq!(listed.iter().map(|snapshot| snapshot.damaged).collect::<Vec<_>>(), [false, false, true]);
	assert_eq!(listed[2].created_at, "2026-01-02T03:04:05Z".parse::<DateTime<Utc>>().expect("timestamp"));
	store.delete(1, &listed[2].id).await?;
	assert_eq!(store.list(1).await?.len(), 2, "a damaged snapshot can be deleted");
	Ok(())
}

#[tokio::test]
async fn relocation_moves_or_leaves_snapshots() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path().join("data"))?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
		 VALUES (1, 1, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.execute(db.pool())
	.await?;
	let source = dir.path().join("server");
	fs::create_dir_all(&source)?;
	fs::write(source.join("level.dat"), vec![3u8; 4000])?;
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;
	let taken = store.snapshot(1, source.clone(), "manual", OverLimit::Refuse, &task).await?;

	let elsewhere = dir.path().join("elsewhere");
	assert!(store.check_location(paths.backups_dir.join("inner"), true).await.is_err(), "nested folders are refused");
	assert!(store.check_location("relative".into(), true).await.is_err(), "relative folders are refused");
	store.relocate(elsewhere.clone(), true, true, &task).await?;
	assert_eq!(store.location(), dunce::canonicalize(&elsewhere)?);
	assert_eq!(BackupStore::saved_location(&db).await?, Some(dunce::canonicalize(&elsewhere)?));
	assert!(!paths.backups_dir.join("1").exists());
	assert_eq!(store.list(1).await?.len(), 1);
	let restored = dir.path().join("restored");
	store.restore(1, &taken.id, restored.clone(), None, &task).await?;
	assert_eq!(fs::read(restored.join("level.dat"))?, vec![3u8; 4000]);

	store.relocate(paths.backups_dir.clone(), false, false, &task).await?;
	assert_eq!(BackupStore::saved_location(&db).await?, None);
	assert!(store.list(1).await?.is_empty(), "snapshots left behind drop out of the panel");
	store.relocate(elsewhere, false, true, &task).await?;
	assert_eq!(store.list(1).await?.len(), 2, "pointing back at the old folder brings them back");
	Ok(())
}

#[tokio::test]
async fn deleted_servers_keep_or_drop_their_backups() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path().join("data"))?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	for id in [1, 2, 3] {
		sqlx::query(
			"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (?, 1, 'test', 'vanilla', '1.21.4', '')",
		)
		.bind(id)
		.execute(db.pool())
		.await?;
	}
	let source = dir.path().join("server");
	fs::create_dir_all(&source)?;
	fs::write(source.join("level.dat"), vec![5u8; 3000])?;
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;
	let kept = store.snapshot(1, source.clone(), "manual", OverLimit::Refuse, &task).await?;
	store.snapshot(2, source.clone(), "manual", OverLimit::Refuse, &task).await?;
	store.snapshot(3, source.clone(), "manual", OverLimit::Refuse, &task).await?;

	sqlx::query("DELETE FROM instances WHERE id IN (1, 2, 3)").execute(db.pool()).await?;
	let record = ServerRecord { name: "Survival".into(), owner_id: Some(1), ..ServerRecord::default() };
	let key = store.keep_deleted(1, &record).await?.expect("server 1 had backups");
	store.discard_deleted(2).await?;
	assert!(!paths.backups_dir.join("2").exists());
	assert!(store.keep_deleted(2, &record).await?.is_none(), "nothing is left to keep");

	BackupStore::open(&paths.backups_dir, db.clone()).await?;
	let listed = store.deleted_servers().await?;
	assert_eq!(listed.len(), 2, "server 3 was deleted without the panel, so its backups are found at boot");
	let survival = store.deleted_server(&key).await?;
	assert_eq!(survival.server.expect("record").name, "Survival");
	assert_eq!(survival.snapshots[0].id, kept.id);

	let target = dir.path().join("recovered");
	store.restore_deleted(&key, &kept.id, target.clone(), &task).await?;
	assert_eq!(fs::read(target.join("level.dat"))?, vec![5u8; 3000]);

	let elsewhere = dir.path().join("elsewhere");
	store.relocate(elsewhere.clone(), true, true, &task).await?;
	assert_eq!(store.deleted_servers().await?.len(), 2, "kept backups move with the folder");
	assert!(!paths.backups_dir.exists());
	store.remove_deleted(&key).await?;
	assert_eq!(store.deleted_servers().await?.len(), 1);
	assert!(store.deleted_server("1-../../x").await.is_err());
	Ok(())
}

#[tokio::test]
async fn templates_share_chunks_and_move_with_the_folder() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path().join("data"))?;
	let db = Db::open(&paths).await?;
	let source = dir.path().join("server");
	fs::create_dir_all(source.join("mods"))?;
	fs::create_dir_all(source.join("world"))?;
	let payload: Vec<u8> = (0..2_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8).collect();
	fs::write(source.join("mods/big.jar"), &payload)?;
	fs::write(source.join("world/level.dat"), b"world")?;
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;

	let first = store.save_template(source.clone(), vec!["/world/".into()], &task).await?;
	let size = store.templates_size().await?;
	let second = store.save_template(source.clone(), Vec::new(), &task).await?;
	assert_eq!(first.file_count, 1);
	assert_eq!(second.file_count, 2);
	assert!(store.templates_size().await? < size + payload.len() as u64 / 2, "the jar is stored once");
	let mut ids = store.template_ids().await?;
	ids.sort();
	assert_eq!(ids, [first.id.clone(), second.id.clone()]);

	let elsewhere = dir.path().join("elsewhere");
	store.relocate(elsewhere, true, true, &task).await?;
	let target = dir.path().join("new-server");
	store.restore_template(&first.id, target.clone(), &task).await?;
	assert_eq!(fs::read(target.join("mods/big.jar"))?, payload);
	assert!(!target.join("world").exists());

	store.remove_template(&second.id).await?;
	assert_eq!(store.template_ids().await?, [first.id.as_str()]);
	store.remove_template(&first.id).await?;
	assert_eq!(store.templates_size().await?, 0, "removing the last template frees its chunks");
	assert!(store.restore_template("../x", target, &task).await.is_err());
	Ok(())
}
