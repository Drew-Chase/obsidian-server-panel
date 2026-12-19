use std::fs;
use std::path::Path;
use std::sync::Arc;

use obsidian_backups::BackupStore;
use obsidian_common::{CommonError, EventBus, Loader, Paths, TaskRegistry, TaskStatus};
use obsidian_content::{ContentManager, PortableContent};
use obsidian_db::Db;
use obsidian_instances::{CreateInstance, InstanceManager, UpdateInstance, read_server_properties};
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;
use serde_json::Value;

use crate::{CloneRequest, CreateFromTemplateRequest, SaveTemplateRequest, TemplateManager, UpdateTemplateRequest};

struct Setup {
	_dir: tempfile::TempDir,
	db: Db,
	tasks: TaskRegistry,
	instances: Arc<InstanceManager>,
	content: Arc<ContentManager>,
	templates: TemplateManager,
}

async fn setup() -> Setup {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	let db = Db::open(&paths).await.unwrap();
	let bus = EventBus::new();
	let tasks = TaskRegistry::new(bus.clone());
	let java = Arc::new(JavaManager::new(db.clone(), paths.clone()));
	let instances = Arc::new(InstanceManager::new(
		db.clone(),
		paths.clone(),
		bus,
		tasks.clone(),
		java,
		Arc::new(UpnpManager::new()),
		MetricsStore::open(&paths.metrics_file()).await.unwrap(),
	));
	let content = Arc::new(ContentManager::new(db.clone(), paths.clone(), tasks.clone()));
	let backups = Arc::new(BackupStore::open(&paths.backups_dir, db.clone()).await.unwrap());
	let templates = TemplateManager::new(db.clone(), Arc::clone(&instances), Arc::clone(&content), backups, tasks.clone());
	Setup { _dir: dir, db, tasks, instances, content, templates }
}

async fn add_user(db: &Db, name: &str) -> i64 {
	sqlx::query_scalar("INSERT INTO users (username, password_hash, is_admin, instance_limit) VALUES (?, 'x', 0, 5) RETURNING id")
		.bind(name)
		.fetch_one(db.pool())
		.await
		.unwrap()
}

fn write(root: &Path, relative: &str, bytes: &[u8]) {
	let path = root.join(relative);
	fs::create_dir_all(path.parent().unwrap()).unwrap();
	fs::write(path, bytes).unwrap();
}

fn jar_record() -> PortableContent {
	PortableContent {
		filename: "sodium.jar".into(),
		name: Some("Sodium".into()),
		project_id: Some("AANobbMI".into()),
		version_id: Some("v1".into()),
		icon: Some(vec![1, 2, 3]),
		platform: Some(1),
		kind: 0,
		mod_id: Some("sodium".into()),
		depends: "[]".into(),
		minecraft_range: None,
		metadata_version: 1,
		match_attempted: true,
		pinned: true,
	}
}

async fn source_server(setup: &Setup, owner: i64) -> i64 {
	let create = CreateInstance {
		name: "Survival".into(),
		slug: None,
		loader: Loader::Custom,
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
	let instance = setup.instances.create(create, owner).await.unwrap();
	let patch = UpdateInstance { memory_max_mb: Some(6144), jvm_args: Some("-XX:+UseG1GC".into()), ..UpdateInstance::default() };
	setup.instances.update(instance.id, patch).await.unwrap();
	let dir = &instance.directory;
	write(dir, "server.properties", b"motd=Hello\nrcon.password=secret\nserver-port=25565\n");
	write(dir, "server.jar", b"jar");
	write(dir, "mods/sodium.jar", b"mod");
	write(dir, "world/level.dat", b"level");
	write(dir, "world_nether/level.dat", b"nether");
	write(dir, "logs/latest.log", b"log");
	write(dir, "ops.json", b"[]");
	write(dir, ".obsidian/databases/main.sql", b"dump");
	write(dir, "server-icon.png", b"png");
	setup.content.adopt_content(instance.id, &[jar_record()]).await.unwrap();
	instance.id
}

async fn finished(setup: &Setup, task_id: u64) -> Value {
	let task = setup.tasks.get(task_id).unwrap();
	assert_eq!(task.status, TaskStatus::Finished, "{:?}", task.error);
	task.result.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn clones_with_or_without_the_world() {
	let setup = setup().await;
	let owner = add_user(&setup.db, "alice").await;
	let source = source_server(&setup, owner).await;

	let request = CloneRequest { name: "Test copy".into(), include_world: false, accept_eula: true };
	let pending = setup.templates.begin_clone(source, request, owner).await.unwrap();
	let task_id = pending.task_id();
	assert!(setup.templates.begin_clone(source, clone_request(), owner).await.is_err(), "one copy at a time");
	setup.templates.run_clone(pending).await;
	let id = finished(&setup, task_id).await["instance_id"].as_i64().unwrap();

	let copy = setup.instances.get(id).await.unwrap();
	let original = setup.instances.get(source).await.unwrap();
	let dir = &copy.directory;
	assert_eq!(fs::read(dir.join("mods/sodium.jar")).unwrap(), b"mod");
	assert!(dir.join("ops.json").exists(), "a clone keeps its operators");
	for left in ["world", "world_nether", "logs", ".obsidian"] {
		assert!(!dir.join(left).exists(), "{left} is not copied");
	}
	let properties = read_server_properties(dir).await.unwrap();
	assert_eq!(properties["motd"], "Hello");
	assert_ne!(properties["rcon.password"], "secret", "the clone gets its own RCON password");
	assert_eq!(properties["server-port"], copy.port.to_string());
	assert_ne!(copy.port, original.port);
	assert_ne!(copy.rcon_port, original.rcon_port);
	assert_eq!((copy.memory_max_mb, copy.jvm_args.as_str()), (6144, "-XX:+UseG1GC"));
	assert_eq!(copy.icon_path, Some(dir.join("server-icon.png")));
	let rows = setup.content.portable_content(id).await.unwrap();
	assert_eq!(rows.len(), 1);
	assert_eq!((rows[0].project_id.as_deref(), rows[0].pinned), (Some("AANobbMI"), true));

	let pending = setup.templates.begin_clone(source, clone_request(), owner).await.unwrap();
	let task_id = pending.task_id();
	setup.templates.run_clone(pending).await;
	let id = finished(&setup, task_id).await["instance_id"].as_i64().unwrap();
	let dir = setup.instances.get(id).await.unwrap().directory;
	assert_eq!(fs::read(dir.join("world_nether/level.dat")).unwrap(), b"nether");
}

fn clone_request() -> CloneRequest {
	CloneRequest { name: "With world".into(), include_world: true, accept_eula: true }
}

#[tokio::test(flavor = "multi_thread")]
async fn templates_are_private_until_shared_and_create_servers() {
	let setup = setup().await;
	let alice = add_user(&setup.db, "alice").await;
	let bob = add_user(&setup.db, "bob").await;
	let source = source_server(&setup, alice).await;

	let request = SaveTemplateRequest { name: "Modded base".into(), description: "Sodium".into(), include_world: false, shared: false };
	let pending = setup.templates.begin_save(source, request, alice).await.unwrap();
	let task_id = pending.task_id();
	setup.templates.run_save(pending).await;
	let template = finished(&setup, task_id).await["template_id"].as_i64().unwrap();

	let listed = setup.templates.list(alice, false).await.unwrap().templates;
	assert_eq!(listed.len(), 1);
	assert!(listed[0].available && listed[0].can_manage);
	assert_eq!((listed[0].content_count, listed[0].memory_max_mb, listed[0].includes_world), (1, 6144, false));
	assert!(setup.templates.list(bob, false).await.unwrap().templates.is_empty());
	let use_it = || CreateFromTemplateRequest { name: "Bob's server".into(), port: None, accept_eula: true };
	assert!(matches!(setup.templates.begin_create(template, use_it(), bob, false).await, Err(CommonError::NotFound(_))));

	let share = UpdateTemplateRequest { shared: Some(true), ..UpdateTemplateRequest::default() };
	setup.templates.update(template, share, alice, false).await.unwrap();
	let seen = setup.templates.list(bob, false).await.unwrap().templates;
	assert!(seen.len() == 1 && !seen[0].can_manage);
	let rename = UpdateTemplateRequest { name: Some("Mine".into()), ..UpdateTemplateRequest::default() };
	assert!(matches!(setup.templates.update(template, rename, bob, false).await, Err(CommonError::Forbidden(_))));

	let pending = setup.templates.begin_create(template, use_it(), bob, false).await.unwrap();
	let task_id = pending.task_id();
	setup.templates.run_create(pending).await;
	let id = finished(&setup, task_id).await["instance_id"].as_i64().unwrap();
	let server = setup.instances.get(id).await.unwrap();
	assert_eq!((server.owner_id, server.loader, server.memory_max_mb), (bob, Loader::Custom, 6144));
	let dir = &server.directory;
	assert_eq!(fs::read(dir.join("mods/sodium.jar")).unwrap(), b"mod");
	assert!(!dir.join("ops.json").exists(), "operators are not handed out with a template");
	assert!(!dir.join("world").exists());
	assert_ne!(read_server_properties(dir).await.unwrap()["rcon.password"], "secret");
	assert_eq!(setup.content.portable_content(id).await.unwrap().len(), 1);

	assert!(setup.templates.delete(template, bob, false).await.is_err());
	setup.templates.delete(template, alice, false).await.unwrap();
	assert!(setup.templates.list(alice, false).await.unwrap().templates.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn clones_respect_the_instance_limit_and_the_eula() {
	let setup = setup().await;
	let owner = add_user(&setup.db, "alice").await;
	let source = source_server(&setup, owner).await;
	sqlx::query("UPDATE users SET instance_limit = 1 WHERE id = ?").bind(owner).execute(setup.db.pool()).await.unwrap();
	assert!(matches!(setup.templates.begin_clone(source, clone_request(), owner).await, Err(CommonError::Forbidden(_))));
	let unaccepted = CloneRequest { accept_eula: false, ..clone_request() };
	assert!(matches!(setup.templates.begin_clone(source, unaccepted, owner).await, Err(CommonError::Invalid(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clone_moves_its_web_map_off_the_source_port() {
	let setup = setup().await;
	let owner = add_user(&setup.db, "alice").await;
	let source = source_server(&setup, owner).await;
	let dir = setup.instances.get(source).await.unwrap().directory;
	write(&dir, "plugins/squaremap-paper-1.3.4.jar", b"");
	write(&dir, "plugins/squaremap/config.yml", b"settings:\n  internal-webserver:\n    enabled: true\n    port: 8080\n");
	assert_eq!(setup.instances.maps(source).await.unwrap()[0].port_conflict, None);

	let pending = setup.templates.begin_clone(source, clone_request(), owner).await.unwrap();
	let task_id = pending.task_id();
	setup.templates.run_clone(pending).await;
	let result = finished(&setup, task_id).await;
	assert_eq!(result["notes"], serde_json::json!([]));
	let maps = setup.instances.maps(result["instance_id"].as_i64().unwrap()).await.unwrap();
	assert_ne!(maps[0].settings.port, 8080);
	assert_eq!(maps[0].port_conflict, None);
	assert_eq!(setup.instances.maps(source).await.unwrap()[0].settings.port, 8080, "the source keeps its port");
}
