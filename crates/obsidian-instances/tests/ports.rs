use std::collections::HashSet;
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, InstanceManager, PortUse, UpdateInstance};
use obsidian_java::JavaManager;
use obsidian_maps::{MapKind, MapSettings};
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;
use tokio::sync::Mutex;

/// The tests share the host's ports, so one that holds a port could make another's pick look taken between
/// choosing and claiming it.
static HOST_PORTS: Mutex<()> = Mutex::const_new(());

fn custom(name: &str, port: Option<u16>) -> CreateInstance {
	CreateInstance {
		name: name.into(),
		slug: None,
		loader: Loader::Custom,
		mc_version: "1.21.4".into(),
		loader_version: None,
		java_runtime_id: None,
		java_component: None,
		port,
		upnp_enabled: Some(false),
		accept_eula: true,
		imported: false,
		defer_install: true,
	}
}

async fn open(dir_name: &str) -> (Arc<InstanceManager>, Db, i64) {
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
	sqlx::query("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES ('owner', 'x', 1, 100)")
		.execute(db.pool())
		.await
		.expect("insert user");
	let owner = sqlx::query_scalar("SELECT id FROM users WHERE username = 'owner'").fetch_one(db.pool()).await.expect("user id");
	(Arc::new(manager), db, owner)
}

fn conflict_about(outcome: Result<impl std::fmt::Debug, CommonError>, holder: &str) {
	match outcome {
		Err(CommonError::Conflict(message)) => assert!(message.contains(holder), "{message}"),
		other => panic!("expected a conflict naming {holder}, got {other:?}"),
	}
}

fn map(port: u16) -> MapSettings {
	MapSettings { enabled: true, port, bind: None }
}

#[tokio::test(flavor = "multi_thread")]
async fn servers_created_at_once_never_share_a_port() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db, owner) = open("ports-concurrent").await;
	let creates = (0..8).map(|n| {
		let manager = Arc::clone(&manager);
		tokio::spawn(async move { manager.create(custom(&format!("Server {n}"), None), owner).await })
	});
	let mut game = HashSet::new();
	let mut rcon = HashSet::new();
	for create in creates {
		let instance = create.await.expect("join").expect("create");
		assert!(game.insert(instance.port), "game port {} handed out twice", instance.port);
		assert!(rcon.insert(instance.rcon_port.expect("rcon port")), "RCON port handed out twice");
	}
	let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM port_allocations").fetch_one(db.pool()).await.expect("count");
	assert_eq!(rows, 16);
}

#[tokio::test(flavor = "multi_thread")]
async fn ports_in_use_on_the_host_are_skipped_and_refused() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _db, owner) = open("ports-host").await;
	let busy = manager.next_free_port(owner).await.expect("free port");
	let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, busy)).expect("hold the port");
	assert_ne!(manager.next_free_port(owner).await.expect("next port"), busy);
	conflict_about(manager.create(custom("Busy", Some(busy)), owner).await, "in use by another program");
	drop(listener);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_panel_and_sftp_ports_belong_to_the_panel() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _db, owner) = open("ports-system").await;
	let server = manager.create(custom("Server", None), owner).await.expect("create");
	let panel = manager.next_free_port(owner).await.expect("free port");
	manager.reserve_system_ports(&[(PortUse::Panel, panel)]).await.expect("reserve panel");
	let sftp = manager.next_free_port(owner).await.expect("free port");
	assert_ne!(sftp, panel);
	manager
		.reserve_system_ports(&[(PortUse::Panel, panel), (PortUse::Sftp, sftp), (PortUse::Sftp, 0)])
		.await
		.expect("reserve panel and SFTP");

	conflict_about(manager.create(custom("Clash", Some(panel)), owner).await, "the panel");
	let moved = manager.update(server.id, UpdateInstance { port: Some(sftp), ..Default::default() }).await;
	conflict_about(moved, "the panel's SFTP server");
	conflict_about(manager.claim_map_port(server.id, MapKind::Bluemap, &map(panel)).await, "the panel");

	manager.reserve_system_ports(&[(PortUse::Panel, server.port)]).await.expect("the panel takes the server's port");
	let free = manager.next_free_port(owner).await.expect("free port");
	assert_ne!(free, server.port);
	assert_eq!(free, panel, "the port the panel moved away from is free again");
}

#[tokio::test(flavor = "multi_thread")]
async fn map_ports_are_allocated_like_server_ports() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _db, owner) = open("ports-maps").await;
	let first = manager.create(custom("First", None), owner).await.expect("create first");
	let second = manager.create(custom("Second", None), owner).await.expect("create second");
	let map_port = manager.next_free_port(owner).await.expect("free port");

	manager.claim_map_port(first.id, MapKind::Squaremap, &map(map_port)).await.expect("claim");
	manager.claim_map_port(first.id, MapKind::Squaremap, &map(map_port)).await.expect("claiming again is a no-op");
	conflict_about(manager.claim_map_port(second.id, MapKind::Dynmap, &map(map_port)).await, "another server's squaremap web server");
	conflict_about(manager.claim_map_port(first.id, MapKind::Dynmap, &map(map_port)).await, "this server's squaremap web server");
	conflict_about(manager.claim_map_port(second.id, MapKind::Dynmap, &map(first.port)).await, "another server");
	conflict_about(manager.claim_map_port(first.id, MapKind::Dynmap, &map(first.port)).await, "server port");
	assert!(matches!(
		manager.claim_map_port(first.id, MapKind::Dynmap, &map(*obsidian_rcon::RCON_PORTS.start())).await,
		Err(CommonError::Invalid(_))
	));
	conflict_about(manager.create(custom("Third", Some(map_port)), owner).await, "another server's squaremap web server");

	let off = MapSettings { enabled: false, ..map(map_port) };
	manager.claim_map_port(first.id, MapKind::Squaremap, &off).await.expect("turn the map off");
	manager.claim_map_port(second.id, MapKind::Dynmap, &map(map_port)).await.expect("the port is free again");
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_server_frees_its_ports() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db, owner) = open("ports-delete").await;
	let first = manager.create(custom("First", None), owner).await.expect("create");
	let map_port = manager.next_free_port(owner).await.expect("free port");
	manager.claim_map_port(first.id, MapKind::Bluemap, &map(map_port)).await.expect("claim");
	manager.delete(first.id).await.expect("delete");
	let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM port_allocations").fetch_one(db.pool()).await.expect("count");
	assert_eq!(rows, 0);
	let second = manager.create(custom("Second", Some(first.port)), owner).await.expect("reuse the port");
	assert_eq!(second.port, first.port);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_move_keeps_the_old_port() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db, owner) = open("ports-refused").await;
	let first = manager.create(custom("First", None), owner).await.expect("create first");
	let second = manager.create(custom("Second", None), owner).await.expect("create second");
	conflict_about(manager.update(first.id, UpdateInstance { port: Some(second.port), ..Default::default() }).await, "another server");
	let held: i64 = sqlx::query_scalar("SELECT port FROM port_allocations WHERE instance_id = ? AND purpose = 'game'")
		.bind(first.id)
		.fetch_one(db.pool())
		.await
		.expect("first keeps its port");
	assert_eq!(held, i64::from(first.port));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_servers_on_the_default_map_port_are_told_about_it() {
	let _host = HOST_PORTS.lock().await;
	let (manager, _db, owner) = open("ports-map-defaults").await;
	let mut servers = Vec::new();
	for name in ["First", "Second"] {
		let server = manager.create(custom(name, None), owner).await.expect("create");
		let plugins = server.directory.join("plugins");
		std::fs::create_dir_all(&plugins).expect("plugins folder");
		std::fs::write(plugins.join("squaremap-paper-1.3.4.jar"), b"").expect("plugin jar");
		servers.push(server);
	}

	let first = manager.maps(servers[0].id).await.expect("first maps");
	assert_eq!(first[0].port_conflict, None);
	let second = manager.maps(servers[1].id).await.expect("second maps");
	let clash = second[0].port_conflict.as_deref().expect("the second map is told about the clash");
	assert!(clash.contains("another server's squaremap web server"), "{clash}");

	std::fs::remove_file(servers[0].directory.join("plugins/squaremap-paper-1.3.4.jar")).expect("remove plugin");
	assert!(manager.maps(servers[0].id).await.expect("first maps").is_empty());
	assert_eq!(manager.maps(servers[1].id).await.expect("second maps")[0].port_conflict, None);
}
