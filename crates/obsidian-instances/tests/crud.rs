use std::path::PathBuf;
use std::sync::Arc;

use obsidian_auth::Role;
use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, InstanceManager, Operation, UpdateInstance};
use obsidian_metrics::MetricsStore;
use obsidian_java::JavaManager;
use obsidian_net::UpnpManager;
use tokio::sync::Mutex;

/// Every test here takes ports, and the host check would see another test's probe as a port in use.
static HOST_PORTS: Mutex<()> = Mutex::const_new(());

fn request(name: &str, port: Option<u16>) -> CreateInstance {
	CreateInstance {
		name: name.into(),
		slug: None,
		loader: Loader::Vanilla,
		mc_version: "1.21.4".into(),
		loader_version: None,
		java_runtime_id: None,
		java_component: None,
		port,
		upnp_enabled: None,
		accept_eula: true,
		imported: false,
		defer_install: false,
	}
}

async fn open(dir_name: &str) -> (InstanceManager, Paths, Db) {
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
	(manager, paths, db)
}

async fn add_user(db: &Db, username: &str, instance_limit: i64) -> i64 {
	sqlx::query("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES (?, 'x', 0, ?)")
		.bind(username)
		.bind(instance_limit)
		.execute(db.pool())
		.await
		.expect("insert user");
	sqlx::query_scalar("SELECT id FROM users WHERE username = ?")
		.bind(username)
		.fetch_one(db.pool())
		.await
		.expect("user id")
}

#[tokio::test(flavor = "multi_thread")]
async fn instance_crud_round_trip() {
	let _host = HOST_PORTS.lock().await;
	let (manager, paths, db) = open("instances-crud").await;
	let alice = add_user(&db, "alice", 2).await;

	let expected = manager.next_free_port(alice).await.expect("next port");
	let first = manager.create(request("First", None), alice).await.expect("create first");
	assert_eq!(first.port, expected);
	assert_eq!(first.directory, paths.instance_dir(first.id));
	let second = manager.create(request("Second", None), alice).await.expect("create second");
	assert!(second.port > first.port);
	assert!(matches!(
		manager.create(request("Third", None), alice).await,
		Err(CommonError::Forbidden(_))
	));

	let target = manager.next_free_port(alice).await.expect("free port");
	let moved = manager
		.update(first.id, UpdateInstance { port: Some(target), memory_max_mb: Some(4096), ..Default::default() })
		.await
		.expect("update");
	assert_eq!(moved.port, target);
	assert_eq!(moved.memory_max_mb, 4096);
	assert!(matches!(
		manager.update(second.id, UpdateInstance { port: Some(target), ..Default::default() }).await,
		Err(CommonError::Conflict(_))
	));

	let properties = std::collections::BTreeMap::from([("motd".to_owned(), "hello".to_owned())]);
	manager.set_properties(first.id, properties).await.expect("set properties");
	let stored = manager.properties(first.id).await.expect("read properties");
	assert_eq!(stored.get("server-port").map(String::as_str), Some(target.to_string().as_str()));
	assert_eq!(stored.get("motd").map(String::as_str), Some("hello"));

	assert_eq!(manager.list_for(alice).await.expect("list").len(), 2);
	while manager.status(first.id).await.expect("status").installing {
		tokio::time::sleep(std::time::Duration::from_millis(20)).await;
	}
	manager.delete(first.id).await.expect("delete");
	assert!(matches!(manager.get(first.id).await, Err(CommonError::NotFound(_))));
	assert!(!first.directory.exists());
	assert_eq!(manager.list_for(alice).await.expect("list").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_create_does_not_start_install() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _paths, db) = open("instances-custom").await;
	let owner = add_user(&db, "bob", 1).await;

	let custom = CreateInstance { loader: Loader::Custom, ..request("Custom", None) };
	let created = manager.create(custom, owner).await.expect("create custom");
	assert_eq!(created.loader, Loader::Custom);
	assert!(created.directory.exists());
	assert!(!manager.status(created.id).await.expect("status").installing);
}

#[tokio::test(flavor = "multi_thread")]
async fn rcon_ports_are_unique_and_kept_apart_from_game_ports() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _paths, db) = open("instances-rcon").await;
	let owner = add_user(&db, "carol", 3).await;
	let first = manager.create(request("First", None), owner).await.expect("create first");
	let second = manager.create(request("Second", None), owner).await.expect("create second");
	let (first_rcon, second_rcon) = (first.rcon_port.expect("first rcon"), second.rcon_port.expect("second rcon"));
	assert!(first.rcon_enabled && second.rcon_enabled);
	assert_ne!(first_rcon, second_rcon);
	assert!(obsidian_rcon::RCON_PORTS.contains(&first_rcon) && obsidian_rcon::RCON_PORTS.contains(&second_rcon));

	assert!(matches!(manager.create(request("Clash", Some(first_rcon)), owner).await, Err(CommonError::Invalid(_))));
	assert!(matches!(
		manager.update(first.id, UpdateInstance { port: Some(second_rcon), ..Default::default() }).await,
		Err(CommonError::Invalid(_))
	));
	let off = manager
		.update(first.id, UpdateInstance { rcon_enabled: Some(false), ..Default::default() })
		.await
		.expect("turn rcon off");
	assert!(!off.rcon_enabled);
}

#[tokio::test(flavor = "multi_thread")]
async fn overriding_an_import_hands_its_software_to_the_panel() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _paths, db) = open("instances-import-override").await;
	let owner = add_user(&db, "dave", 1).await;
	let created = manager
		.create(CreateInstance { imported: true, ..request("Imported", None) }, owner)
		.await
		.expect("create imported");

	let renamed = manager
		.update(created.id, UpdateInstance { name: Some("Renamed".into()), override_import: true, ..Default::default() })
		.await
		.expect("rename");
	assert!(renamed.imported);

	let change = UpdateInstance { mc_version: Some("1.21.5".into()), ..Default::default() };
	assert!(matches!(manager.update(created.id, change.clone()).await, Err(CommonError::Invalid(_))));
	let forced = manager
		.update(created.id, UpdateInstance { override_import: true, ..change })
		.await
		.expect("force the change");
	assert!(!forced.imported);
	assert_eq!(forced.mc_version, "1.21.5");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operation_keeps_the_server_to_itself() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _paths, db) = open("instances-operations").await;
	let owner = add_user(&db, "erin", 1).await;
	let id = manager
		.create(CreateInstance { loader: Loader::Custom, ..request("Busy", None) }, owner)
		.await
		.expect("create")
		.id;
	let conflict = |outcome: Result<(), CommonError>, running: &str| match outcome {
		Err(CommonError::Conflict(message)) => assert!(message.contains(running), "{message}"),
		other => panic!("expected a conflict about the {running}, got {other:?}"),
	};

	let restore = manager.begin_operation(id, Operation::Restore).expect("restore");
	conflict(manager.start(id).await, "restore");
	conflict(manager.reinstall(id).await, "restore");
	conflict(manager.delete(id).await, "restore");
	conflict(manager.begin_operation(id, Operation::Backup).map(drop), "restore");
	drop(restore);

	let backup = manager.begin_operation(id, Operation::Backup).expect("the restore was released");
	conflict(manager.delete(id).await, "backup");
	assert!(
		matches!(manager.start(id).await, Err(CommonError::Invalid(_))),
		"a backup does not block a start, which fails here only because nothing is installed"
	);
	drop(backup);
	manager.delete(id).await.expect("delete");
}

#[tokio::test(flavor = "multi_thread")]
async fn transfer_moves_the_server_and_its_quota() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _paths, db) = open("instances-transfer").await;
	let alice = add_user(&db, "alice", 2).await;
	let bob = add_user(&db, "bob", 1).await;
	let created = manager
		.create(CreateInstance { loader: Loader::Custom, ..request("Shared", Some(25570)) }, alice)
		.await
		.expect("create");
	sqlx::query("INSERT INTO instance_members (instance_id, user_id, role, permissions) VALUES (?, ?, 'viewer', 1)")
		.bind(created.id)
		.bind(bob)
		.execute(db.pool())
		.await
		.expect("add member");

	assert!(matches!(manager.transfer(created.id, alice, alice, None).await, Err(CommonError::Conflict(_))));
	assert!(matches!(manager.transfer(created.id, alice, 9999, None).await, Err(CommonError::NotFound(_))));

	assert!(matches!(manager.transfer(created.id, bob, alice, None).await, Err(CommonError::Conflict(_))));
	manager.transfer(created.id, alice, bob, Some(Role::Operator)).await.expect("transfer");
	let moved = manager.get(created.id).await.expect("get");
	assert_eq!(moved.owner_id, bob);
	assert_eq!(moved.port, 25570);
	let members: Vec<(i64, String)> = sqlx::query_as("SELECT user_id, role FROM instance_members WHERE instance_id = ?")
		.bind(created.id)
		.fetch_all(db.pool())
		.await
		.expect("members");
	assert_eq!(members, vec![(alice, "operator".to_owned())]);

	assert_eq!(manager.list_for(bob).await.expect("bob list").len(), 1);
	assert!(manager.create(request("Over", None), bob).await.is_err());
	let carol = add_user(&db, "carol", 0).await;
	assert!(matches!(manager.transfer(created.id, bob, carol, None).await, Err(CommonError::Conflict(_))));

	manager.transfer(created.id, bob, alice, None).await.expect("hand back");
	let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instance_members WHERE instance_id = ?")
		.bind(created.id)
		.fetch_one(db.pool())
		.await
		.expect("count");
	assert_eq!(remaining, 0);
}
