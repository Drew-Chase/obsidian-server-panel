use std::net::TcpListener as StdListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{EventBus, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{InstanceManager, UpdateInstance};
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;
use obsidian_runner::RunState;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const INSTANCE: i64 = 1;

async fn open(dir_name: &str) -> (InstanceManager, Db, PathBuf) {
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
	(manager, db, dir.join("server"))
}

fn free_port() -> u16 {
	StdListener::bind(("0.0.0.0", 0)).expect("bind").local_addr().expect("address").port()
}

fn varint(mut value: u32, out: &mut Vec<u8>) {
	loop {
		let byte = (value & 0x7F) as u8;
		value >>= 7;
		if value == 0 {
			out.push(byte);
			return;
		}
		out.push(byte | 0x80);
	}
}

fn packet(id: u8, payload: &[u8]) -> Vec<u8> {
	let mut body = vec![id];
	body.extend_from_slice(payload);
	let mut framed = Vec::new();
	varint(body.len() as u32, &mut framed);
	framed.extend(body);
	framed
}

fn string(text: &str, out: &mut Vec<u8>) {
	varint(text.len() as u32, out);
	out.extend_from_slice(text.as_bytes());
}

/// Logs in as `name` and returns the reason the sleeping server gives for turning the login away.
async fn join(port: u16, name: &str) -> String {
	let mut stream = TcpStream::connect(("127.0.0.1", port)).await.expect("connect");
	let mut handshake = Vec::new();
	varint(769, &mut handshake);
	string("localhost", &mut handshake);
	handshake.extend_from_slice(&port.to_be_bytes());
	varint(2, &mut handshake);
	let mut login = Vec::new();
	string(name, &mut login);
	login.extend_from_slice(&[0; 16]);
	stream.write_all(&[packet(0x00, &handshake), packet(0x00, &login)].concat()).await.expect("send");
	let reply = tokio::time::timeout(Duration::from_secs(20), read_packet(&mut stream)).await.expect("reply in time");
	assert_eq!(reply.first(), Some(&0x00), "a login disconnect");
	String::from_utf8_lossy(&reply).into_owned()
}

async fn read_packet(stream: &mut TcpStream) -> Vec<u8> {
	let mut length = 0usize;
	for shift in (0..35).step_by(7) {
		let byte = stream.read_u8().await.expect("length");
		length |= usize::from(byte & 0x7F) << shift;
		if byte & 0x80 == 0 {
			break;
		}
	}
	let mut body = vec![0; length];
	stream.read_exact(&mut body).await.expect("body");
	body
}

async fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
	for _ in 0..100 {
		if check() {
			return;
		}
		tokio::time::sleep(Duration::from_millis(50)).await;
	}
	panic!("timed out waiting until {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sleeping_server_answers_pings_and_wakes_for_players_it_admits() {
	let (manager, db, directory) = open("instances-sleep").await;
	std::fs::create_dir_all(&directory).expect("server folder");
	std::fs::write(directory.join("server.properties"), "motd=Night Shift\nwhite-list=true\nmax-players=7\n").expect("properties");
	std::fs::write(directory.join("whitelist.json"), r#"[{"uuid":"8667ba71-b85a-4004-af54-457a9734eed7","name":"Steve"}]"#).expect("whitelist");
	let port = free_port();
	sqlx::query("INSERT INTO users (id, username, password_hash, instance_limit) VALUES (1, 'alice', 'x', 5)")
		.execute(db.pool())
		.await
		.expect("user");
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, port, wake_on_join, directory) VALUES (?, 1, 'night', 'vanilla', '1.21.4', ?, 1, ?)",
	)
	.bind(INSTANCE)
	.bind(i64::from(port))
	.bind(directory.to_string_lossy())
	.execute(db.pool())
	.await
	.expect("instance");

	manager.rest_all().await.expect("rest");
	wait_until("the server sleeps", || manager.is_sleeping(INSTANCE)).await;
	assert!(manager.status(INSTANCE).await.expect("status").sleeping);

	let mut stream = TcpStream::connect(("127.0.0.1", port)).await.expect("connect");
	let status = craftping::tokio::ping(&mut stream, "127.0.0.1", port, 769).await.expect("ping");
	drop(stream);
	assert_eq!(status.protocol, 769, "the client's protocol is echoed while no reply is stored");
	assert_eq!((status.online_players, status.max_players), (0, 7));
	let description = status.description.expect("description").to_string();
	assert!(description.contains("Night Shift") && description.contains("Sleeping"), "{description}");

	let stranger = join(port, "Stranger").await;
	assert!(stranger.contains("not whitelisted"), "{stranger}");
	assert_eq!(manager.status(INSTANCE).await.expect("status").state, RunState::Stopped);

	let steve = join(port, "Steve").await;
	assert!(steve.contains("could not start"), "a server that is not installed fails to start: {steve}");
	let console = manager.console_backlog(INSTANCE, 50).await.expect("console");
	assert!(console.iter().any(|line| line.contains("Steve tried to join")), "{console:?}");
	wait_until("the server sleeps again after the failed start", || manager.is_sleeping(INSTANCE)).await;

	manager.update(INSTANCE, UpdateInstance { wake_on_join: Some(false), ..UpdateInstance::default() }).await.expect("update");
	assert!(!manager.is_sleeping(INSTANCE));
	StdListener::bind(("0.0.0.0", port)).expect("the port is free once wake on join is off");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_suspended_server_does_not_sleep() {
	let (manager, db, directory) = open("instances-sleep-suspended").await;
	std::fs::create_dir_all(&directory).expect("server folder");
	let port = free_port();
	sqlx::query("INSERT INTO users (id, username, password_hash, instance_limit) VALUES (1, 'alice', 'x', 5)")
		.execute(db.pool())
		.await
		.expect("user");
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, port, wake_on_join, directory) VALUES (?, 1, 'night', 'vanilla', '1.21.4', ?, 1, ?)",
	)
	.bind(INSTANCE)
	.bind(i64::from(port))
	.bind(directory.to_string_lossy())
	.execute(db.pool())
	.await
	.expect("instance");
	manager.rest(INSTANCE).await;
	wait_until("the server sleeps", || manager.is_sleeping(INSTANCE)).await;

	manager.suspend(INSTANCE, None).await.expect("suspend");
	wait_until("the suspended server stops sleeping", || !manager.is_sleeping(INSTANCE)).await;
	manager.unsuspend(INSTANCE).await.expect("unsuspend");
	wait_until("the server sleeps once the suspension is lifted", || manager.is_sleeping(INSTANCE)).await;
	manager.delete(INSTANCE).await.expect("delete");
	assert!(!manager.is_sleeping(INSTANCE));
	StdListener::bind(("0.0.0.0", port)).expect("the port is free once the server is deleted");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_server_sleeps_once_the_panel_shuts_down() {
	let (manager, db, directory) = open("instances-sleep-shutdown").await;
	std::fs::create_dir_all(&directory).expect("server folder");
	let port = free_port();
	sqlx::query("INSERT INTO users (id, username, password_hash, instance_limit) VALUES (1, 'alice', 'x', 5)")
		.execute(db.pool())
		.await
		.expect("user");
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, port, wake_on_join, directory) VALUES (?, 1, 'night', 'vanilla', '1.21.4', ?, 1, ?)",
	)
	.bind(INSTANCE)
	.bind(i64::from(port))
	.bind(directory.to_string_lossy())
	.execute(db.pool())
	.await
	.expect("instance");
	manager.rest(INSTANCE).await;
	wait_until("the server sleeps", || manager.is_sleeping(INSTANCE)).await;

	manager.stop_all().await;
	assert!(!manager.is_sleeping(INSTANCE));
	manager.rest(INSTANCE).await;
	assert!(!manager.is_sleeping(INSTANCE), "no listener comes back while the panel shuts down");
	StdListener::bind(("0.0.0.0", port)).expect("the port is free once the panel shuts down");
}
