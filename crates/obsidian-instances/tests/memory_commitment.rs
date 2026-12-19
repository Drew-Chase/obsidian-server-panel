use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{EventBus, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::InstanceManager;
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;

async fn add(db: &Db, id: i64, memory_max: i64, auto_start: bool) {
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory, port, memory_max, auto_start) \
		 VALUES (?, 1, ?, 'vanilla', '1.21.4', '', ?, ?, ?)",
	)
	.bind(id)
	.bind(format!("server {id}"))
	.bind(25_564 + id)
	.bind(memory_max)
	.bind(auto_start)
	.execute(db.pool())
	.await
	.expect("instance");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_servers_that_start_with_the_panel_are_counted() {
	let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("instances-memory-commitment");
	let _ = std::fs::remove_dir_all(&dir);
	let paths = Paths::new(&dir).expect("paths");
	let db = Db::open(&paths).await.expect("db");
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'x')").execute(db.pool()).await.expect("user");
	add(&db, 1, 2048, true).await;
	add(&db, 2, 4096, true).await;
	add(&db, 3, 8192, false).await;
	let bus = EventBus::new();
	let manager = InstanceManager::new(
		db.clone(),
		paths.clone(),
		bus.clone(),
		TaskRegistry::new(bus),
		Arc::new(JavaManager::new(db.clone(), paths.clone())),
		Arc::new(UpnpManager::new()),
		MetricsStore::open(&paths.metrics_file()).await.expect("metrics"),
	);

	let all = manager.memory_commitment(None).await.expect("commitment");
	assert_eq!((all.count, all.total_mb), (2, 6144));
	let without_first = manager.memory_commitment(Some(1)).await.expect("commitment");
	assert_eq!((without_first.count, without_first.total_mb), (1, 4096));
}
