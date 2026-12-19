use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use obsidian_common::{CommonError, EventBus, Paths, Result, TaskHandle, TaskRegistry};
use obsidian_db::Db;

use crate::model::OverLimit;
use crate::offsite::OffsiteConfig;
use crate::offsite::objects::memory::MemoryObjects;
use crate::store::BackupStore;

const PASSPHRASE: &str = "correct horse battery staple";

struct Fixture {
	_dir: tempfile::TempDir,
	db: Db,
	store: BackupStore,
	source: PathBuf,
	bucket: Arc<MemoryObjects>,
	task: TaskHandle,
}

fn config() -> OffsiteConfig {
	OffsiteConfig {
		bucket: "backups".into(),
		access_key_id: "key".into(),
		secret_access_key: "secret".into(),
		passphrase: PASSPHRASE.into(),
		..OffsiteConfig::default()
	}
}

async fn fixture(keep: OffsiteConfig) -> Result<Fixture> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path().join("data"))?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	sqlx::query("INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (1, 1, 'test', 'vanilla', '1.21.4', '')")
		.execute(db.pool())
		.await?;
	let source = dir.path().join("server");
	fs::create_dir_all(&source)?;
	let store = BackupStore::open(&paths.backups_dir, db.clone()).await?;
	let bucket = Arc::new(MemoryObjects::default());
	store.set_offsite_objects(keep, bucket.clone());
	let task = TaskRegistry::new(EventBus::new()).create("test", "test", None);
	Ok(Fixture { _dir: dir, db, store, source, bucket, task })
}

fn world(source: &Path, file: &str, seed: &str, len: usize) -> Vec<u8> {
	let mut bytes = vec![0; len];
	blake3::Hasher::new().update(seed.as_bytes()).finalize_xof().fill(&mut bytes);
	fs::write(source.join(file), &bytes).unwrap();
	bytes
}

impl Fixture {
	async fn backup(&self) -> Result<String> {
		Ok(self.store.snapshot(1, self.source.clone(), "manual", OverLimit::Refuse, &self.task).await?.id)
	}

	async fn remote_ids(&self) -> Vec<String> {
		let mut ids: Vec<String> = self.store.offsite_list(1, true).await.unwrap().snapshots.into_iter().map(|s| s.id).collect();
		ids.sort();
		ids
	}

	fn chunk_objects(&self) -> usize {
		self.bucket.keys().iter().filter(|key| key.contains("/chunks/")).count()
	}
}

#[tokio::test]
async fn an_uploaded_backup_restores_after_the_local_copy_is_gone() -> Result<()> {
	let keep_all = OffsiteConfig { keep_hourly: 0, keep_daily: 0, keep_weekly: 0, keep_monthly: 0, ..config() };
	let f = fixture(keep_all).await?;
	let level = world(&f.source, "level.dat", "a", 900_000);
	let first = f.backup().await?;
	f.store.upload_offsite(1, &first, &f.task).await?;
	let chunks = f.chunk_objects();
	assert!(chunks > 0);
	assert!(f.bucket.keys().iter().any(|key| key == "obsidian/obsidian-backups.json"));

	world(&f.source, "extra.dat", "b", 1000);
	let second = f.backup().await?;
	let puts = f.bucket.puts();
	f.store.upload_offsite(1, &second, &f.task).await?;
	assert!(f.bucket.puts() - puts <= 2, "only the new chunk and the index are sent again");

	f.store.delete(1, &first).await?;
	f.store.delete(1, &second).await?;
	let listing = f.store.offsite_list(1, true).await?;
	assert_eq!(listing.snapshots.len(), 2);
	assert!(listing.snapshots.iter().all(|snapshot| !snapshot.local));

	fs::write(f.source.join("level.dat"), b"broken")?;
	f.store.restore_offsite(1, &first, f.source.clone(), None, &f.task).await?;
	assert_eq!(fs::read(f.source.join("level.dat"))?, level);
	assert!(!f.source.join("extra.dat").exists());
	assert!(f.store.list(1).await?.iter().any(|snapshot| snapshot.id == first), "the copy is back in the panel");
	Ok(())
}

#[tokio::test]
async fn the_bucket_only_sees_ciphertext() -> Result<()> {
	let f = fixture(config()).await?;
	let level = world(&f.source, "level.dat", "a", 70_000);
	let id = f.backup().await?;
	f.store.upload_offsite(1, &id, &f.task).await?;
	let needle = &level[1000..1032];
	for key in f.bucket.keys() {
		let body = crate::offsite::objects::Objects::get(f.bucket.as_ref(), &key).await?.unwrap();
		assert!(!body.windows(needle.len()).any(|window| window == needle), "{key} holds plain data");
		assert!(!key.contains(&blake3::hash(&level).to_hex().to_string()));
	}
	Ok(())
}

#[tokio::test]
async fn retention_removes_old_copies_and_their_chunks_but_keeps_locked_ones() -> Result<()> {
	let keep_one = OffsiteConfig { keep_hourly: 0, keep_daily: 1, keep_weekly: 0, keep_monthly: 0, ..config() };
	let f = fixture(keep_one).await?;
	world(&f.source, "level.dat", "a", 300_000);
	let first = f.backup().await?;
	f.store.upload_offsite(1, &first, &f.task).await?;
	let first_chunks = f.chunk_objects();

	world(&f.source, "level.dat", "b", 300_000);
	let second = f.backup().await?;
	f.store.upload_offsite(1, &second, &f.task).await?;
	assert_eq!(f.remote_ids().await, vec![second.clone()]);
	assert_eq!(f.chunk_objects(), first_chunks, "the old backup's chunks went with it");

	f.store.set_locked(1, &second, true).await?;
	world(&f.source, "level.dat", "c", 300_000);
	let third = f.backup().await?;
	f.store.upload_offsite(1, &third, &f.task).await?;
	assert_eq!(f.remote_ids().await, vec![second.clone(), third]);
	assert!(matches!(f.store.delete_offsite(1, &second).await, Err(CommonError::Conflict(_))));
	Ok(())
}

#[tokio::test]
async fn a_copy_retention_would_remove_at_once_is_refused_unless_locked() -> Result<()> {
	let keep_one = OffsiteConfig { keep_hourly: 0, keep_daily: 1, keep_weekly: 0, keep_monthly: 0, ..config() };
	let f = fixture(keep_one).await?;
	world(&f.source, "level.dat", "a", 5000);
	let older = f.backup().await?;
	world(&f.source, "level.dat", "b", 5000);
	let newer = f.backup().await?;
	f.store.upload_offsite(1, &newer, &f.task).await?;
	let puts = f.bucket.puts();
	assert!(matches!(f.store.upload_offsite(1, &older, &f.task).await, Err(CommonError::Conflict(_))));
	assert_eq!(f.bucket.puts(), puts, "nothing was sent for a copy that would be removed");
	f.store.set_locked(1, &older, true).await?;
	f.store.upload_offsite(1, &older, &f.task).await?;
	assert_eq!(f.remote_ids().await.len(), 2);
	Ok(())
}

#[tokio::test]
async fn a_lost_index_is_rebuilt_from_the_bucket() -> Result<()> {
	let f = fixture(config()).await?;
	world(&f.source, "level.dat", "a", 5000);
	let id = f.backup().await?;
	let uploaded = f.store.upload_offsite(1, &id, &f.task).await?;
	sqlx::query("DELETE FROM offsite_snapshots").execute(f.db.pool()).await?;
	assert!(f.store.offsite_list(1, false).await?.snapshots.is_empty(), "the bucket was already checked this run");
	let listing = f.store.offsite_list(1, true).await?;
	assert_eq!(listing.snapshots.len(), 1);
	assert_eq!(listing.snapshots[0].size_bytes, uploaded.size_bytes);
	assert!(listing.snapshots[0].local);
	Ok(())
}

#[tokio::test]
async fn another_passphrase_cannot_use_the_bucket() -> Result<()> {
	let f = fixture(config()).await?;
	world(&f.source, "level.dat", "a", 5000);
	let id = f.backup().await?;
	f.store.upload_offsite(1, &id, &f.task).await?;
	f.store.set_offsite_objects(OffsiteConfig { passphrase: "a different passphrase".into(), ..config() }, f.bucket.clone());
	let error = f.store.upload_offsite(1, &id, &f.task).await.unwrap_err();
	assert!(error.to_string().contains("passphrase does not match"), "{error}");
	assert!(f.store.offsite_state().error.is_some());
	Ok(())
}

#[tokio::test]
async fn a_damaged_copy_fails_to_restore_and_leaves_nothing_behind() -> Result<()> {
	let f = fixture(config()).await?;
	world(&f.source, "level.dat", "a", 400_000);
	let id = f.backup().await?;
	f.store.upload_offsite(1, &id, &f.task).await?;
	f.store.delete(1, &id).await?;
	let chunk = f.bucket.keys().into_iter().find(|key| key.contains("/chunks/")).unwrap();
	f.bucket.corrupt(&chunk);
	assert!(f.store.restore_offsite(1, &id, f.source.clone(), None, &f.task).await.is_err());
	assert!(f.store.list(1).await?.is_empty());
	assert_eq!(f.store.stats(1).await?.stored_bytes, 0, "chunks fetched before the failure were cleaned up");
	Ok(())
}

#[tokio::test]
async fn nothing_is_sent_without_a_target() -> Result<()> {
	let f = fixture(config()).await?;
	f.store.set_offsite(None)?;
	world(&f.source, "level.dat", "a", 5000);
	let id = f.backup().await?;
	assert!(matches!(f.store.upload_offsite(1, &id, &f.task).await, Err(CommonError::Conflict(_))));
	assert!(!f.store.offsite_list(1, false).await?.configured);
	Ok(())
}
