use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, InstanceManager, SuspensionScope};
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;

async fn open(dir_name: &str) -> (InstanceManager, Db) {
	let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir_name);
	let _ = std::fs::remove_dir_all(&dir);
	let paths = Paths::new(&dir).expect("paths");
	let db = Db::open(&paths).await.expect("db");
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
	(manager, db)
}

async fn execute(db: &Db, sql: &'static str) {
	sqlx::query(sql).execute(db.pool()).await.expect(sql);
}

#[tokio::test(flavor = "multi_thread")]
async fn suspended_servers_and_accounts_cannot_start_or_grow() {
	let (manager, db) = open("instances-suspension").await;
	execute(&db, "INSERT INTO users (id, username, password_hash, instance_limit) VALUES (1, 'alice', 'x', 5)").await;
	execute(
		&db,
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (1, 1, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.await;
	assert_eq!(manager.suspension(1).await.expect("suspension"), None);

	assert!(manager.suspend(1, Some(" Abuse report ")).await.expect("suspend"));
	assert!(!manager.suspend(1, Some("Abuse report")).await.expect("suspend again"));
	let suspension = manager.suspension(1).await.expect("suspension").expect("suspended");
	assert_eq!(suspension.scope, SuspensionScope::Server);
	assert_eq!(suspension.reason.as_deref(), Some("Abuse report"));
	assert!(matches!(manager.start(1).await, Err(CommonError::Forbidden(_))));
	assert!(manager.suspensions().await.expect("suspensions").contains_key(&1));

	assert!(manager.unsuspend(1).await.expect("unsuspend"));
	assert!(!manager.unsuspend(1).await.expect("unsuspend again"));
	assert_eq!(manager.suspension(1).await.expect("suspension"), None);

	execute(&db, "UPDATE users SET suspended_at = unixepoch(), suspension_reason = 'Unpaid' WHERE id = 1").await;
	let suspension = manager.suspension(1).await.expect("suspension").expect("suspended through the account");
	assert_eq!(suspension.scope, SuspensionScope::Account);
	assert!(matches!(manager.start(1).await, Err(CommonError::Forbidden(_))));
	let request = CreateInstance {
		name: "Second".into(),
		slug: None,
		loader: Loader::Vanilla,
		mc_version: "1.21.4".into(),
		loader_version: None,
		java_runtime_id: None,
		java_component: None,
		port: None,
		upnp_enabled: None,
		accept_eula: true,
		imported: false,
		defer_install: true,
	};
	assert!(matches!(manager.create(request, 1).await, Err(CommonError::Forbidden(_))));
	assert!(manager.halt(1).await.is_ok(), "halting a stopped server is a no-op");
	assert!(manager.suspension(2).await.is_err());
}
