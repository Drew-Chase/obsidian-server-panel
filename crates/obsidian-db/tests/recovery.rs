use std::path::Path;

use obsidian_common::Paths;
use obsidian_db::{CopyKind, Db};

async fn close(db: Db) {
	db.pool().close().await;
}

async fn set(db: &Db, value: &str) {
	sqlx::query("INSERT OR REPLACE INTO settings (key, value) VALUES ('probe', ?)").bind(value).execute(db.pool()).await.unwrap();
}

async fn get(db: &Db) -> String {
	sqlx::query_scalar("SELECT value FROM settings WHERE key = 'probe'").fetch_one(db.pool()).await.unwrap()
}

async fn panel(dir: &Path, copied: &str, current: &str) -> Paths {
	let paths = Paths::new(dir).unwrap();
	let db = Db::open(&paths).await.unwrap();
	set(&db, copied).await;
	db.create_copy(CopyKind::Daily).await.unwrap();
	set(&db, current).await;
	db.flush().await.unwrap();
	close(db).await;
	paths
}

#[tokio::test]
async fn a_damaged_database_is_replaced_by_its_newest_copy() {
	for damage in [&b""[..], b"not a database, but long enough to look at"] {
		let dir = tempfile::tempdir().unwrap();
		let paths = panel(dir.path(), "copied", "current").await;
		std::fs::write(paths.database_file(), damage).unwrap();
		let db = Db::open(&paths).await.unwrap();
		assert_eq!(get(&db).await, "copied");
		assert_eq!(std::fs::read(&db.recovery().unwrap().damaged).unwrap(), damage);
		close(db).await;
		let db = Db::open(&paths).await.unwrap();
		assert!(db.recovery().is_none());
		close(db).await;
	}
}

#[tokio::test]
async fn without_a_copy_the_damaged_file_is_left_alone() {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	std::fs::write(paths.database_file(), "broken").unwrap();
	let error = Db::open(&paths).await.unwrap_err().to_string();
	assert!(error.contains("obsidian database restore"), "{error}");
	assert_eq!(std::fs::read(paths.database_file()).unwrap(), b"broken");
}

#[tokio::test]
async fn a_staged_copy_replaces_the_database_and_signs_everyone_out() {
	let dir = tempfile::tempdir().unwrap();
	let paths = panel(dir.path(), "copied", "current").await;
	let db = Db::open(&paths).await.unwrap();
	let name = db.copies().list().unwrap()[0].name.clone();
	assert!(db.copies().stage(&paths.config_file()).await.is_err());
	db.copies().stage(&db.copies().path(&name).unwrap()).await.unwrap();
	set(&db, "later").await;
	db.flush().await.unwrap();
	close(db).await;

	let db = Db::open(&paths).await.unwrap();
	assert_eq!(get(&db).await, "copied");
	assert!(db.copies().staged().is_none());
	let kept = db.copies().newest(CopyKind::BeforeRestore).unwrap().unwrap();
	db.copies().stage(&db.copies().path(&kept.name).unwrap()).await.unwrap();
	close(db).await;
	let db = Db::open(&paths).await.unwrap();
	assert_eq!(get(&db).await, "later");
	close(db).await;
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_owner_can_read_the_files() {
	use std::os::unix::fs::PermissionsExt;
	let dir = tempfile::tempdir().unwrap();
	let paths = panel(dir.path(), "copied", "current").await;
	std::fs::set_permissions(paths.database_file(), std::fs::Permissions::from_mode(0o644)).unwrap();
	let db = Db::open(&paths).await.unwrap();
	let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
	assert_eq!(mode(&paths.database_file()), 0o600);
	assert_eq!(mode(db.copies().dir()), 0o700);
	let copy = db.copies().list().unwrap()[0].name.clone();
	assert_eq!(mode(&db.copies().path(&copy).unwrap()), 0o600);
	close(db).await;
}
