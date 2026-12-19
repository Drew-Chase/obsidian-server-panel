use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{BanOptions, CreateInstance, InstanceManager, PlayerAction};
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;

const NOTCH_OFFLINE: &str = "b50ad385-829d-3141-a216-7e7d7539ba7f";

async fn offline_instance(dir_name: &str) -> (InstanceManager, Db, i64, PathBuf) {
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
	sqlx::query("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES ('owner', 'x', 0, 5)")
		.execute(db.pool())
		.await
		.expect("insert user");
	let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'owner'").fetch_one(db.pool()).await.unwrap();
	let instance = manager
		.create(
			CreateInstance {
				name: "Players".into(),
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
			},
			owner,
		)
		.await
		.expect("create");
	std::fs::write(instance.directory.join("server.properties"), "online-mode=false\n").unwrap();
	(manager, db, instance.id, instance.directory)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_player_who_never_joined_can_be_managed_on_an_offline_server() {
	let (manager, _db, id, dir) = offline_instance("players-never-joined").await;
	manager.player_action(id, "Notch", PlayerAction::Op, BanOptions::default()).await.unwrap();
	manager.player_action(id, "Notch", PlayerAction::Whitelist, BanOptions::default()).await.unwrap();
	let options = BanOptions { reason: Some("griefing".into()), duration: Some(Duration::from_secs(3600)) };
	manager.player_action(id, "Notch", PlayerAction::Ban, options).await.unwrap();

	let players = manager.players(id).await.unwrap();
	let notch = players.iter().find(|player| player.name == "Notch").expect("listed");
	assert_eq!(notch.uuid.as_deref(), Some(NOTCH_OFFLINE));
	assert!(notch.op && notch.whitelisted && notch.banned);
	let ban = notch.ban.as_ref().expect("ban details");
	assert_eq!(ban.reason.as_deref(), Some("griefing"));
	assert!(ban.expires.is_some());

	let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("banned-players.json")).unwrap()).unwrap();
	assert_eq!(stored[0]["uuid"], NOTCH_OFFLINE);
	assert_ne!(stored[0]["expires"], "forever");

	manager.player_action(id, "Notch", PlayerAction::Pardon, BanOptions::default()).await.unwrap();
	assert!(!manager.players(id).await.unwrap().iter().any(|player| player.banned));
}

#[tokio::test(flavor = "multi_thread")]
async fn bans_options_are_refused_for_other_actions() {
	let (manager, _db, id, _dir) = offline_instance("players-options").await;
	let options = BanOptions { reason: Some("nope".into()), duration: None };
	assert!(manager.player_action(id, "Notch", PlayerAction::Op, options).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn ip_bans_can_be_added_listed_and_pardoned() {
	let (manager, _db, id, dir) = offline_instance("players-ip-bans").await;
	manager.ban_ip(id, "203.0.113.9", BanOptions::default()).await.unwrap();
	manager.ban_ip(id, "2001:db8::1", BanOptions { reason: Some("spam".into()), duration: Some(Duration::from_secs(600)) }).await.unwrap();
	assert!(manager.ban_ip(id, "not an ip", BanOptions::default()).await.is_err());

	let bans = manager.ip_bans(id).await.unwrap();
	assert_eq!(bans.len(), 2);
	let spam = bans.iter().find(|ban| ban.ip == "2001:db8::1").unwrap();
	assert_eq!(spam.details.reason.as_deref(), Some("spam"));
	assert!(spam.details.expires.is_some());
	assert!(dir.join("banned-ips.json").exists());

	manager.pardon_ip(id, "203.0.113.9").await.unwrap();
	assert_eq!(manager.ip_bans(id).await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn expired_temporary_bans_are_lifted_on_a_stopped_server() {
	let (manager, db, id, dir) = offline_instance("players-expiry").await;
	let options = BanOptions { reason: None, duration: Some(Duration::from_secs(3600)) };
	manager.player_action(id, "Notch", PlayerAction::Ban, options.clone()).await.unwrap();
	manager.ban_ip(id, "203.0.113.9", options).await.unwrap();
	sqlx::query("UPDATE temporary_bans SET expires_at = 1").execute(db.pool()).await.unwrap();

	manager.reattach_all().await.unwrap();
	for _ in 0..50 {
		let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM temporary_bans").fetch_one(db.pool()).await.unwrap();
		if left == 0 {
			break;
		}
		tokio::time::sleep(Duration::from_millis(100)).await;
	}
	let banned: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("banned-players.json")).unwrap()).unwrap();
	let banned_ips: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("banned-ips.json")).unwrap()).unwrap();
	assert_eq!(banned.as_array().unwrap().len(), 0);
	assert_eq!(banned_ips.as_array().unwrap().len(), 0);
}
