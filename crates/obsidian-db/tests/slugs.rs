use obsidian_common::Paths;
use obsidian_db::Db;
use obsidian_db::slugs::{free_slug, is_taken};

fn temp_paths(name: &str) -> (std::path::PathBuf, Paths) {
	let dir = std::env::temp_dir().join(format!("obsidian-db-{name}-{}", std::process::id()));
	let _ = std::fs::remove_dir_all(&dir);
	let paths = Paths::new(&dir).unwrap();
	(dir, paths)
}

async fn add_server(db: &Db, name: &str) -> i64 {
	sqlx::query_scalar("INSERT INTO instances (owner_id, name, loader, mc_version, directory) VALUES (1, ?, 'vanilla', '1.21.4', '') RETURNING id")
		.bind(name)
		.fetch_one(db.pool())
		.await
		.unwrap()
}

async fn slugs(db: &Db) -> Vec<String> {
	sqlx::query_scalar("SELECT slug FROM instances ORDER BY id").fetch_all(db.pool()).await.unwrap()
}

#[tokio::test]
async fn servers_from_before_slugs_get_unique_ones_when_the_database_opens() {
	let (dir, paths) = temp_paths("slug-backfill");
	let db = Db::open(&paths).await.unwrap();
	sqlx::query("INSERT INTO users (id, username, password_hash) VALUES (1, 'owner', 'x')").execute(db.pool()).await.unwrap();
	for name in ["Survival", "Survival", "survival!", "Creative SMP", "www", "!!!", "Survival 2"] {
		add_server(&db, name).await;
	}
	db.flush().await.unwrap();
	db.pool().close().await;
	drop(db);

	let reopened = Db::open(&paths).await.unwrap();
	assert_eq!(slugs(&reopened).await, ["survival", "survival-2", "survival-3", "creative-smp", "server", "server-2", "survival-2-2"]);
	reopened.pool().close().await;
	let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn aliases_hold_their_slug_until_they_expire() {
	let (dir, paths) = temp_paths("slug-aliases");
	let db = Db::open(&paths).await.unwrap();
	sqlx::query("INSERT INTO users (id, username, password_hash) VALUES (1, 'owner', 'x')").execute(db.pool()).await.unwrap();
	let renamed = add_server(&db, "Lobby").await;
	sqlx::query("INSERT INTO instance_slug_aliases (slug, instance_id, expires_at) VALUES ('hub', ?, unixepoch() + 60), ('old', ?, unixepoch() - 60)")
		.bind(renamed)
		.bind(renamed)
		.execute(db.pool())
		.await
		.unwrap();
	let mut conn = db.pool().acquire().await.unwrap();
	assert!(is_taken(&mut conn, "hub", None).await.unwrap());
	assert!(!is_taken(&mut conn, "hub", Some(renamed)).await.unwrap());
	assert!(!is_taken(&mut conn, "old", None).await.unwrap());
	assert_eq!(free_slug(&mut conn, "Hub", None).await.unwrap().as_str(), "hub-2");
	drop(conn);
	db.pool().close().await;
	let _ = std::fs::remove_dir_all(&dir);
}
