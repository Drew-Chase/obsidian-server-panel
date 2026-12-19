use std::net::{Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, ExtraPortUpdate, InstanceManager, NewExtraPort, PortRange, UpdateInstance};
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::{Protocol, UpnpManager};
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

fn extra(name: &str, protocol: Protocol, port: Option<u16>) -> NewExtraPort {
	NewExtraPort { name: name.into(), protocol, port, upnp: None }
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

fn conflict_about<T: std::fmt::Debug>(outcome: Result<T, CommonError>, holder: &str) {
	match outcome {
		Err(CommonError::Conflict(message)) => assert!(message.contains(holder), "{message}"),
		other => panic!("expected a conflict naming {holder}, got {other:?}"),
	}
}

async fn allocation(db: &Db, purpose: &str) -> Option<(i64, String)> {
	sqlx::query_as("SELECT port, protocol FROM port_allocations WHERE purpose = ?")
		.bind(purpose)
		.fetch_optional(db.pool())
		.await
		.expect("read allocation")
}

#[tokio::test(flavor = "multi_thread")]
async fn tcp_and_udp_are_allocated_separately() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("extra-protocols").await;
	let owner = add_user(&db, "owner").await;
	let first = manager.create(custom("First", None), owner).await.expect("first");
	let second = manager.create(custom("Second", None), owner).await.expect("second");

	let geyser = manager.add_extra_port(first.id, extra("Geyser", Protocol::Udp, Some(first.port))).await.expect("UDP on the game port number");
	assert_eq!((geyser.port, geyser.protocol, geyser.conflict.as_deref()), (first.port, Protocol::Udp, None));
	assert_eq!(allocation(&db, &format!("extra:{}", geyser.id)).await, Some((i64::from(first.port), "udp".into())));

	conflict_about(manager.add_extra_port(first.id, extra("Votifier", Protocol::Tcp, Some(first.port))).await, "game port");
	conflict_about(manager.add_extra_port(second.id, extra("Voice", Protocol::Udp, Some(first.port))).await, "another server's extra port");
	conflict_about(manager.add_extra_port(first.id, extra("geyser", Protocol::Tcp, None)).await, "already has a port named");

	let votifier = manager.add_extra_port(first.id, extra("Votifier", Protocol::Tcp, None)).await.expect("picked port");
	assert_ne!(votifier.port, first.port);
	assert_ne!(votifier.port, second.port);
	let moved = manager.update(second.id, UpdateInstance { port: Some(votifier.port), ..Default::default() }).await;
	conflict_about(moved, "another server's extra port");
	assert!(matches!(
		manager.add_extra_port(first.id, extra("RCON", Protocol::Udp, Some(*obsidian_rcon::RCON_PORTS.start()))).await,
		Err(CommonError::Invalid(_))
	));

	let listed = manager.extra_ports(first.id).await.expect("list");
	assert_eq!(listed.iter().map(|port| port.name.as_str()).collect::<Vec<_>>(), ["Geyser", "Votifier"]);
	assert!(listed.iter().all(|port| !port.status.mapped));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_or_protocol_change_takes_the_allocation_along() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("extra-update").await;
	let owner = add_user(&db, "owner").await;
	let first = manager.create(custom("First", None), owner).await.expect("first");
	let second = manager.create(custom("Second", None), owner).await.expect("second");
	let voice = manager.add_extra_port(first.id, extra("Voice", Protocol::Udp, None)).await.expect("voice");
	let other = manager.add_extra_port(second.id, extra("Voice", Protocol::Udp, None)).await.expect("same name on another server");
	assert_ne!(voice.port, other.port);
	let purpose = format!("extra:{}", voice.id);

	let refused = ExtraPortUpdate { port: Some(other.port), ..Default::default() };
	conflict_about(manager.update_extra_port(first.id, voice.id, refused).await, "another server's extra port");
	assert_eq!(allocation(&db, &purpose).await, Some((i64::from(voice.port), "udp".into())));

	let tcp = ExtraPortUpdate { protocol: Some(Protocol::Tcp), name: Some(" Voice chat ".into()), ..Default::default() };
	let changed = manager.update_extra_port(first.id, voice.id, tcp).await.expect("switch to TCP");
	assert_eq!((changed.name.as_str(), changed.protocol), ("Voice chat", Protocol::Tcp));
	assert_eq!(allocation(&db, &purpose).await, Some((i64::from(voice.port), "tcp".into())));

	let wrong_server = manager.update_extra_port(second.id, voice.id, ExtraPortUpdate::default()).await;
	assert!(matches!(wrong_server, Err(CommonError::NotFound(_))));
	assert!(matches!(manager.remove_extra_port(second.id, voice.id).await, Err(CommonError::NotFound(_))));

	manager.remove_extra_port(first.id, voice.id).await.expect("remove");
	assert_eq!(allocation(&db, &purpose).await, None);
	let reuse = ExtraPortUpdate { port: Some(voice.port), protocol: Some(Protocol::Tcp), ..Default::default() };
	manager.update_extra_port(second.id, other.id, reuse).await.expect("the released port is free again");

	manager.delete(second.id).await.expect("delete");
	let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instance_ports").fetch_one(db.pool()).await.expect("count");
	assert_eq!(rows, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn extra_ports_come_from_the_owners_range() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("extra-range").await;
	let alice = add_user(&db, "alice").await;
	let bob = add_user(&db, "bob").await;
	let range = PortRange::new(22000, 22003).expect("range");
	manager.set_port_range(alice, Some(range)).await.expect("set range");
	let server = manager.create(custom("Alice", None), alice).await.expect("server");

	let voice = manager.add_extra_port(server.id, extra("Voice", Protocol::Udp, None)).await.expect("voice");
	assert!(range.contains(voice.port));
	assert_ne!(voice.port, server.port, "a pick prefers a number free in both protocols");
	assert!(matches!(
		manager.add_extra_port(server.id, extra("Outside", Protocol::Udp, Some(24454))).await,
		Err(CommonError::Invalid(message)) if message.contains("22000-22003")
	));
	let bobs = manager.create(custom("Bob", None), bob).await.expect("bob's server");
	conflict_about(manager.add_extra_port(bobs.id, extra("Poach", Protocol::Udp, Some(22003))).await, "another user");

	let overview = manager.port_overview(alice).await.expect("overview");
	let listed = overview.used.iter().find(|used| used.purpose == format!("extra:{}", voice.id)).expect("listed");
	assert_eq!((listed.name.as_deref(), listed.protocol.as_str()), (Some("Voice"), "udp"));

	manager.set_port_range(alice, Some(PortRange::new(22100, 22110).expect("range"))).await.expect("move the range");
	let left = manager.extra_ports(server.id).await.expect("list");
	assert_eq!(left[0].port, voice.port, "extra ports are never moved, since their mod's config is not ours");
	assert!(left[0].conflict.as_deref().is_some_and(|conflict| conflict.contains("outside the port range")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_udp_port_in_use_on_the_host_is_refused_and_skipped() {
	let _host = HOST_PORTS.lock().await;
	let (manager, db) = open("extra-host").await;
	let owner = add_user(&db, "owner").await;
	let server = manager.create(custom("Server", None), owner).await.expect("server");
	let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("bind");
	let busy = socket.local_addr().expect("address").port();
	if obsidian_rcon::RCON_PORTS.contains(&busy) {
		return;
	}
	conflict_about(manager.add_extra_port(server.id, extra("Voice", Protocol::Udp, Some(busy))).await, "in use by another program");
	drop(socket);
	manager.add_extra_port(server.id, extra("Voice", Protocol::Udp, Some(busy))).await.expect("free once the socket is gone");
}
