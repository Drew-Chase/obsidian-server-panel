use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, Forwarding, Instance, InstanceManager, LinkRequest};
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
	sqlx::query("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES ('owner', 'x', 1, 10)")
		.execute(db.pool())
		.await
		.expect("insert user");
	(manager, db)
}

async fn create(manager: &InstanceManager, db: &Db, name: &str, loader: Loader, version: &str) -> Instance {
	let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'owner'").fetch_one(db.pool()).await.expect("owner");
	let request = CreateInstance {
		name: name.into(),
		slug: None,
		loader,
		mc_version: version.into(),
		loader_version: None,
		java_runtime_id: None,
		java_component: None,
		port: None,
		upnp_enabled: None,
		accept_eula: true,
		imported: false,
		defer_install: true,
	};
	manager.create(request, owner).await.expect("create")
}

fn link(server: &Instance) -> LinkRequest {
	LinkRequest { server_id: server.id, name: None, fallback: true }
}

async fn read(server: &Instance, file: &str) -> String {
	tokio::fs::read_to_string(server.directory.join(file)).await.unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn linking_sets_up_forwarding_and_unlinking_restores_the_servers() {
	let (manager, db) = open("proxy-links").await;
	let proxy = create(&manager, &db, "Network", Loader::Velocity, "3.4.0").await;
	let hub = create(&manager, &db, "Hub Lobby", Loader::Paper, "1.21.4").await;
	let survival = create(&manager, &db, "Survival", Loader::Spigot, "1.21.4").await;
	tokio::fs::write(proxy.directory.join("velocity.toml"), "config-version = \"2.7\"\nbind = \"0.0.0.0:25577\"\n").await.expect("seed");
	tokio::fs::write(hub.directory.join("server.properties"), "online-mode=true\nmotd=Hub\n").await.expect("seed");

	let network = manager.set_proxy_links(proxy.id, vec![link(&hub), link(&survival)]).await.expect("link");
	assert_eq!(network.forwarding, Forwarding::Legacy);
	assert_eq!(network.servers.iter().map(|server| server.name.as_str()).collect::<Vec<_>>(), ["hub-lobby", "survival"]);

	let velocity = read(&proxy, "velocity.toml").await;
	assert!(velocity.contains(&format!("bind = \"0.0.0.0:{}\"", proxy.port)), "{velocity}");
	assert!(velocity.contains(&format!("hub-lobby = \"127.0.0.1:{}\"", hub.port)), "{velocity}");
	assert!(velocity.contains("player-info-forwarding-mode = \"LEGACY\""), "{velocity}");
	assert!(proxy.directory.join("forwarding.secret").exists());

	let properties = manager.properties(hub.id).await.expect("hub properties");
	assert_eq!(properties.get("online-mode").map(String::as_str), Some("false"));
	assert_eq!(properties.get("server-ip").map(String::as_str), Some("127.0.0.1"));
	assert!(read(&survival, "spigot.yml").await.contains("bungeecord: true"));

	let edited = BTreeMap::from([("online-mode".to_owned(), "true".to_owned()), ("motd".to_owned(), "Lobby".to_owned())]);
	manager.set_properties(hub.id, edited).await.expect("edit properties");
	let properties = manager.properties(hub.id).await.expect("hub properties");
	assert_eq!(properties.get("online-mode").map(String::as_str), Some("false"));
	assert_eq!(properties.get("motd").map(String::as_str), Some("Lobby"));

	let linked = manager.linked_proxy(hub.id).await.expect("linked proxy").expect("is linked");
	assert_eq!(linked.proxy_id, proxy.id);

	manager.set_proxy_links(proxy.id, vec![link(&survival)]).await.expect("unlink hub");
	let properties = manager.properties(hub.id).await.expect("hub properties");
	assert_eq!(properties.get("online-mode").map(String::as_str), Some("true"));
	assert_eq!(properties.get("server-ip"), None);
	assert!(manager.linked_proxy(hub.id).await.expect("linked proxy").is_none());

	manager.delete(proxy.id).await.expect("delete proxy");
	assert!(read(&survival, "spigot.yml").await.contains("bungeecord: false"));
	assert!(manager.linked_proxy(survival.id).await.expect("linked proxy").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn links_are_checked() {
	let (manager, db) = open("proxy-links-checks").await;
	let first = create(&manager, &db, "First", Loader::Velocity, "3.4.0").await;
	let second = create(&manager, &db, "Second", Loader::Waterfall, "1.21").await;
	let server = create(&manager, &db, "Game", Loader::Paper, "1.21.4").await;

	assert!(matches!(manager.set_proxy_links(first.id, vec![link(&second)]).await, Err(CommonError::Invalid(_))));
	assert!(matches!(manager.set_proxy_links(server.id, vec![]).await, Err(CommonError::Invalid(_))));
	let bad_name = LinkRequest { name: Some("Not Valid".into()), ..link(&server) };
	assert!(matches!(manager.set_proxy_links(first.id, vec![bad_name]).await, Err(CommonError::Invalid(_))));

	let network = manager.set_proxy_links(first.id, vec![link(&server)]).await.expect("link");
	assert_eq!(network.forwarding, Forwarding::Modern);
	assert!(matches!(manager.set_proxy_links(second.id, vec![link(&server)]).await, Err(CommonError::Conflict(_))));
	assert!(matches!(manager.set_properties(first.id, BTreeMap::new()).await, Err(CommonError::Invalid(_))));
}
