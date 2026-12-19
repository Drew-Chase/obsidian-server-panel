use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, InstanceManager, PortRange, UpdateInstance};
use obsidian_java::JavaManager;
use obsidian_maps::{MapKind, MapSettings};
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;
use tokio::sync::Mutex;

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

fn range(start: u16, end: u16) -> PortRange {
	PortRange::new(start, end).expect("range")
}

async fn open(dir_name: &str) -> (Arc<InstanceManager>, Db) {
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
	(Arc::new(manager), db)
}

async fn add_user(db: &Db, username: &str) -> i64 {
	sqlx::query_scalar("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES (?, 'x', 0, 20) RETURNING id")
		.bind(username)
		.fetch_one(db.pool())
		.await
		.expect("insert user")
}

#[tokio::test(flavor = "multi_thread")]
async fn ranged_users_stay_inside_their_range() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("ranges-inside").await;
	let alice = add_user(&db, "alice").await;
	let bob = add_user(&db, "bob").await;
	manager.set_port_range(alice, Some(range(21000, 21002))).await.expect("set range");

	let first = manager.create(custom("First", None), alice).await.expect("first");
	let second = manager.create(custom("Second", None), alice).await.expect("second");
	assert!(range(21000, 21002).contains(first.port) && range(21000, 21002).contains(second.port));
	assert!(matches!(manager.create(custom("Outside", Some(25565)), alice).await, Err(CommonError::Invalid(_))));
	let moved = manager.update(first.id, UpdateInstance { port: Some(21500), ..Default::default() }).await;
	assert!(matches!(moved, Err(CommonError::Invalid(message)) if message.contains("21000-21002")));

	let unranged = manager.create(custom("Bob", None), bob).await.expect("bob");
	assert!(!range(21000, 21002).contains(unranged.port));
	assert!(matches!(manager.create(custom("Poach", Some(21002)), bob).await, Err(CommonError::Conflict(message)) if message.contains("another user")));

	let third = manager.create(custom("Third", None), alice).await.expect("third");
	assert!(range(21000, 21002).contains(third.port));
	assert!(matches!(manager.create(custom("Fourth", None), alice).await, Err(CommonError::Conflict(message)) if message.contains("21000-21002")));

	let overview = manager.port_overview(alice).await.expect("overview");
	assert_eq!(overview.free_count, Some(0));
	assert_eq!(overview.used.iter().filter(|used| used.owned && used.in_range).count(), 3);
	assert!(overview.next_free.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_range_moves_servers_and_maps_into_it() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("ranges-move").await;
	let alice = add_user(&db, "alice").await;
	let bob = add_user(&db, "bob").await;
	manager.set_port_range(alice, Some(range(21020, 21029))).await.expect("alice range");
	let first = manager.create(custom("First", None), bob).await.expect("first");
	let second = manager.create(custom("Second", None), bob).await.expect("second");
	let plugins = first.directory.join("plugins");
	std::fs::create_dir_all(plugins.join("squaremap")).expect("plugin folder");
	std::fs::write(plugins.join("squaremap-paper-1.3.4.jar"), b"").expect("plugin jar");
	std::fs::write(
		plugins.join("squaremap/config.yml"),
		"settings:\n  internal-webserver:\n    enabled: true\n    port: 8080\n",
	)
	.expect("map config");

	let overlapping = manager.set_port_range(bob, Some(range(21025, 21040))).await;
	assert!(matches!(overlapping, Err(CommonError::Conflict(message)) if message.contains("alice")));
	let small = manager.set_port_range(bob, Some(range(21040, 21040))).await;
	assert!(matches!(small, Err(CommonError::Conflict(message)) if message.contains("need")));
	assert!(manager.port_range(bob).await.expect("range").is_none(), "a refused range is not stored");

	let target = range(21040, 21049);
	let moves = manager.set_port_range(bob, Some(target)).await.expect("bob range");
	assert_eq!(moves.len(), 3, "{moves:?}");
	assert!(moves.iter().all(|moved| moved.to.is_some_and(|port| target.contains(port))), "{moves:?}");
	let first = manager.get(first.id).await.expect("first");
	assert!(target.contains(first.port));
	assert!(target.contains(manager.get(second.id).await.expect("second").port));
	let properties = std::fs::read_to_string(first.directory.join("server.properties")).expect("properties");
	assert!(properties.contains(&format!("server-port={}", first.port)), "{properties}");
	let maps = manager.maps(first.id).await.expect("maps");
	assert!(target.contains(maps[0].settings.port));
	assert_eq!(maps[0].port_conflict, None);

	let outside = MapSettings { enabled: true, port: 8123, bind: None };
	assert!(matches!(manager.claim_map_port(first.id, MapKind::Squaremap, &outside).await, Err(CommonError::Invalid(_))));

	assert!(manager.set_port_range(bob, None).await.expect("clear").is_empty());
	assert!(manager.port_range(bob).await.expect("range").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn pinned_ranges_win_and_cannot_be_changed() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("ranges-pinned").await;
	let carol = add_user(&db, "carol").await;
	let dave = add_user(&db, "dave").await;
	manager.set_port_range(dave, Some(range(21062, 21068))).await.expect("dave range");
	let server = manager.create(custom("Server", None), carol).await.expect("server");
	assert!(
		manager
			.pin_port_ranges(&[("a".into(), range(21060, 21065)), ("b".into(), range(21065, 21070))])
			.is_err()
	);
	manager.pin_port_ranges(&[("Carol".into(), range(21060, 21064))]).expect("pin");

	let pinned = manager.port_range(carol).await.expect("range").expect("pinned range");
	assert!(pinned.pinned);
	assert!(manager.port_range(dave).await.expect("range").is_none(), "a stored range overlapping a pin is ignored");
	assert!(matches!(manager.set_port_range(carol, None).await, Err(CommonError::Conflict(message)) if message.contains("OBSIDIAN_PORT_RANGES")));

	manager.apply_pinned_port_ranges().await;
	assert!(range(21060, 21064).contains(manager.get(server.id).await.expect("server").port));
}
