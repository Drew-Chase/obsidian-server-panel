use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_hosting_api::{AccountSlug, Domain, RouteSet, RouteState, paths, parse_port_list};
use obsidian_instances::{AgentClient, CreateInstance, Hosting, InstanceManager, JoinHost, NewExtraPort, ResourceLimits, UpdateInstance};
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::{Protocol, UpnpManager};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const TOKEN: &str = "agent-token-for-tests";

fn request(name: &str, loader: Loader, version: &str) -> CreateInstance {
	CreateInstance {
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
	}
}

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
		Arc::new(UpnpManager::disabled()),
		MetricsStore::open(&paths.metrics_file()).await.expect("metrics"),
	);
	sqlx::query("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES ('owner', 'x', 1, 100)")
		.execute(db.pool())
		.await
		.expect("owner");
	(manager, db)
}

fn hosting(agent: Option<AgentClient>) -> Hosting {
	Hosting {
		domain: Domain::parse("play.example.com").expect("domain"),
		account: AccountSlug::parse("acme").expect("account"),
		published: parse_port_list("25590/udp,25591/tcp").expect("ports"),
		agent,
	}
}

async fn agent() -> (MockServer, AgentClient) {
	let server = MockServer::start().await;
	let report = serde_json::json!({ "routes": [{ "slug": "survival", "state": "routed" }] });
	Mock::given(method("PUT"))
		.and(path(paths::panel::ROUTES))
		.and(header("authorization", format!("Bearer {TOKEN}").as_str()))
		.respond_with(ResponseTemplate::new(200).set_body_json(report))
		.mount(&server)
		.await;
	let client = AgentClient::new(&server.uri(), TOKEN).expect("client");
	(server, client)
}

fn pushed(requests: &[Request]) -> Vec<RouteSet> {
	requests.iter().map(|request| serde_json::from_slice(&request.body).expect("route set")).collect()
}

#[tokio::test]
async fn the_agent_gets_every_reachable_server_with_its_old_addresses() {
	let (manager, db) = open("hosting-routes").await;
	let (server, client) = agent().await;
	manager.set_hosting(hosting(Some(client)));
	let survival = manager.create(request("Survival", Loader::Paper, "1.21.4"), 1).await.expect("paper");
	let old = manager.create(request("Old", Loader::Paper, "1.18.2"), 1).await.expect("old paper");
	let lobby = manager.create(request("Lobby", Loader::Velocity, "3.4.0"), 1).await.expect("velocity");
	let backend = manager.create(request("Backend", Loader::Vanilla, "1.21.4"), 1).await.expect("vanilla");
	sqlx::query("INSERT INTO proxy_links (proxy_id, server_id, name) VALUES (?, ?, 'backend')")
		.bind(lobby.id)
		.bind(backend.id)
		.execute(db.pool())
		.await
		.expect("link");
	manager.update(old.id, UpdateInstance { slug: Some("classic".into()), ..Default::default() }).await.expect("rename");

	let report = manager.sync_routes().await.expect("sync");
	assert_eq!(report.state_of("survival"), RouteState::Routed);
	assert_eq!(manager.route_state(&survival.slug), Some(RouteState::Routed));
	assert_eq!(manager.route_state("classic"), Some(RouteState::NotRouted));

	let sets = pushed(&server.received_requests().await.expect("requests"));
	let set = sets.last().expect("a push");
	let routes: Vec<(&str, bool, Vec<&str>)> = set
		.routes
		.iter()
		.map(|route| (route.slug.as_str(), route.proxy_protocol, route.aliases.iter().map(|alias| alias.as_str()).collect()))
		.collect();
	assert_eq!(routes, vec![("survival", true, vec![]), ("classic", false, vec!["old"]), ("lobby", true, vec![])]);
	assert_eq!(set.routes[0].internal_port, survival.port);
}

#[tokio::test]
async fn changes_are_pushed_without_waiting_for_the_timer() {
	let (manager, _db) = open("hosting-sync-task").await;
	let (server, client) = agent().await;
	manager.set_hosting(hosting(Some(client)));
	let task = manager.spawn_route_sync().expect("sync task");
	let created = manager.create(request("Survival", Loader::Paper, "1.21.4"), 1).await.expect("create");
	let mut seen = Vec::new();
	for _ in 0..50 {
		seen = pushed(&server.received_requests().await.expect("requests"));
		if seen.iter().any(|set| set.routes.iter().any(|route| route.slug.as_str() == created.slug)) {
			break;
		}
		tokio::time::sleep(Duration::from_millis(100)).await;
	}
	task.abort();
	assert!(seen.iter().any(|set| set.routes.len() == 1), "the new server was never pushed: {seen:?}");
}

#[tokio::test]
async fn renamed_servers_keep_their_old_address_for_a_while() {
	let (manager, _db) = open("hosting-slugs").await;
	manager.set_hosting(hosting(None));
	let first = manager.create(request("Survival", Loader::Vanilla, "1.21.4"), 1).await.expect("first");
	let second = manager.create(request("Survival", Loader::Vanilla, "1.21.4"), 1).await.expect("second");
	assert_eq!((first.slug.as_str(), second.slug.as_str()), ("survival", "survival-2"));
	let renamed = manager.update(first.id, UpdateInstance { slug: Some("Main".into()), ..Default::default() }).await.expect("rename");
	assert_eq!(renamed.slug, "main");
	assert_eq!(manager.slug_aliases(first.id).await.expect("aliases"), vec!["survival"]);
	let taken = manager.update(second.id, UpdateInstance { slug: Some("survival".into()), ..Default::default() }).await;
	assert!(matches!(taken, Err(CommonError::Conflict(_))), "{taken:?}");
	let reserved = manager.update(second.id, UpdateInstance { slug: Some("www".into()), ..Default::default() }).await;
	assert!(matches!(reserved, Err(CommonError::Invalid(_))), "{reserved:?}");
	let back = manager.update(first.id, UpdateInstance { slug: Some("survival".into()), ..Default::default() }).await.expect("back");
	assert_eq!(back.slug, "survival");
	assert_eq!(manager.slug_aliases(first.id).await.expect("aliases"), vec!["main"]);
	let address = manager.join_address(&back, None).await.expect("address");
	assert_eq!(address.as_deref(), Some("survival.acme.play.example.com"));
}

#[tokio::test]
async fn hosted_panels_refuse_what_the_host_manages() {
	let (manager, _db) = open("hosting-refusals").await;
	manager.set_hosting(hosting(None));
	let upnp = manager.create(CreateInstance { upnp_enabled: Some(true), ..request("Forwarded", Loader::Vanilla, "1.21.4") }, 1).await;
	assert!(matches!(upnp, Err(CommonError::Forbidden(_))), "{upnp:?}");
	let published = manager.create(CreateInstance { port: Some(25591), ..request("Published", Loader::Vanilla, "1.21.4") }, 1).await;
	assert!(matches!(published, Err(CommonError::Invalid(_))), "{published:?}");
	let server = manager.create(request("Survival", Loader::Vanilla, "1.21.4"), 1).await.expect("create");
	assert!(!server.upnp_enabled);
	assert!(matches!(manager.set_port_range(1, None).await, Err(CommonError::Forbidden(_))));
	assert!(manager.port_ranges().await.expect("ranges").is_empty());
	let extra = |port: Option<u16>, protocol| NewExtraPort { name: format!("extra-{}", port.unwrap_or_default()), port, protocol, upnp: None };
	let unpublished = manager.add_extra_port(server.id, extra(Some(26000), Protocol::Udp)).await;
	assert!(matches!(unpublished, Err(CommonError::Invalid(_))), "{unpublished:?}");
	let wrong_protocol = manager.add_extra_port(server.id, extra(Some(25590), Protocol::Tcp)).await;
	assert!(matches!(wrong_protocol, Err(CommonError::Invalid(_))), "{wrong_protocol:?}");
	let picked = manager.add_extra_port(server.id, extra(None, Protocol::Udp)).await.expect("published UDP port");
	assert_eq!(picked.port, 25590);
	let forwarded = manager.add_extra_port(server.id, NewExtraPort { upnp: Some(true), ..extra(Some(25591), Protocol::Tcp) }).await;
	assert!(matches!(forwarded, Err(CommonError::Forbidden(_))), "{forwarded:?}");
}

#[tokio::test]
async fn self_hosted_join_addresses_name_the_panel_host() {
	let (manager, _db) = open("hosting-join-self").await;
	let server = manager.create(CreateInstance { port: Some(25567), ..request("Survival", Loader::Vanilla, "1.21.4") }, 1).await.expect("create");
	let host = JoinHost::from_authority("mc.example.com:1421");
	assert_eq!(manager.join_address(&server, host.as_ref()).await.expect("address").as_deref(), Some("mc.example.com:25567"));
	assert_eq!(manager.join_address(&server, None).await.expect("address"), None);
	assert_eq!(manager.route_state(&server.slug), None);
}

#[tokio::test]
async fn memory_limits_cap_single_servers_and_the_committed_total() {
	let (manager, _db) = open("hosting-memory").await;
	manager.set_memory_limit(3072);
	let first = manager.create(request("First", Loader::Vanilla, "1.21.4"), 1).await.expect("first");
	assert_eq!(first.memory_max_mb, 2048);
	let too_big = manager.update(first.id, UpdateInstance { memory_max_mb: Some(4096), ..Default::default() }).await;
	assert!(matches!(too_big, Err(CommonError::Invalid(_))), "{too_big:?}");
	manager.update(first.id, UpdateInstance { auto_start: Some(true), ..Default::default() }).await.expect("auto start");
	let second = manager.create(request("Second", Loader::Vanilla, "1.21.4"), 1).await.expect("second");
	let both = manager.update(second.id, UpdateInstance { auto_start: Some(true), ..Default::default() }).await;
	assert!(matches!(both, Err(CommonError::Conflict(_))), "{both:?}");
	manager.update(second.id, UpdateInstance { memory_min_mb: Some(512), memory_max_mb: Some(1024), auto_start: Some(true), ..Default::default() }).await.expect("fits");

	manager.set_user_limits(1, ResourceLimits { memory_limit_mb: Some(1024), disk_limit_gb: Some(5) }).await.expect("user limits");
	let third = manager.create(request("Third", Loader::Vanilla, "1.21.4"), 1).await.expect("third");
	assert_eq!(third.memory_max_mb, 1024);
	let limits = manager.disk_limits().await.expect("disk limits");
	assert_eq!(limits.len(), 1);
	assert_eq!(limits[0].servers.len(), 3);
	let capped = manager.set_limits(third.id, ResourceLimits { memory_limit_mb: Some(512), disk_limit_gb: None }).await.expect("server limits");
	assert_eq!(capped.memory_limit_mb, Some(512));
	let over = manager.update(third.id, UpdateInstance { memory_max_mb: Some(1025), ..Default::default() }).await;
	assert!(matches!(over, Err(CommonError::Invalid(_))), "{over:?}");
}
