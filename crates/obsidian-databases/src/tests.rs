use obsidian_auth::SecretBox;
use obsidian_common::{CommonError, Paths};
use obsidian_db::Db;

use crate::manager::{DEFAULT_LIMIT, DatabaseManager};
use crate::model::{HostInput, NewDatabase};
use crate::store::{self, DatabaseRow};

const CLOSED_PORT_URL: &str = "mysql://root:secret@127.0.0.1:1/?name=Local&max_databases=5";

struct Fixture {
	_dir: tempfile::TempDir,
	manager: DatabaseManager,
	instance: i64,
}

async fn fixture(env_limit: Option<u32>) -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	let db = Db::open(&paths).await.unwrap();
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'x')").execute(db.pool()).await.unwrap();
	let instance = sqlx::query_scalar("INSERT INTO instances (owner_id, name, loader, mc_version, directory) VALUES (1, 'a', 'vanilla', '1.21', 'a') RETURNING id")
		.fetch_one(db.pool())
		.await
		.unwrap();
	let manager = DatabaseManager::new(db, SecretBox::from_key([3; 32]), paths, env_limit);
	Fixture { _dir: dir, manager, instance }
}

impl Fixture {
	async fn managed_host(&self) -> i64 {
		self.manager.sync_managed_host(Some(CLOSED_PORT_URL)).await.unwrap();
		self.manager.hosts().await.unwrap()[0].id
	}

	async fn insert_database(&self, host_id: i64, name: &str) {
		let row = DatabaseRow {
			id: 0,
			instance_id: self.instance,
			host_id,
			name: name.into(),
			username: format!("u_{name}"),
			password: self.manager.seal("pw").unwrap(),
			remote: "%".into(),
			created_at: 0,
		};
		store::insert_database(self.manager.pool(), &row).await.unwrap();
	}
}

fn request(host_id: i64) -> NewDatabase {
	NewDatabase { host_id, name: "luckperms".into(), remote: None }
}

#[tokio::test]
async fn limits_fall_back_from_server_to_panel_to_built_in() {
	let f = fixture(None).await;
	assert_eq!(f.manager.default_limit().await.unwrap().limit, DEFAULT_LIMIT);
	assert_eq!(f.manager.set_default_limit(5).await.unwrap().source.as_deref(), Some("panel"));
	let limit = f.manager.limit(f.instance).await.unwrap();
	assert_eq!((limit.limit, limit.custom), (5, false));
	let limit = f.manager.set_limit(f.instance, Some(1)).await.unwrap();
	assert_eq!((limit.limit, limit.custom), (1, true));
	assert_eq!(f.manager.set_limit(f.instance, None).await.unwrap().limit, 5);
}

#[tokio::test]
async fn the_environment_pins_the_default_limit() {
	let f = fixture(Some(9)).await;
	let default = f.manager.default_limit().await.unwrap();
	assert_eq!((default.limit, default.source.as_deref()), (9, Some("env")));
	assert!(matches!(f.manager.set_default_limit(1).await, Err(CommonError::Conflict(_))));
}

#[tokio::test]
async fn the_managed_host_follows_the_environment() {
	let f = fixture(None).await;
	let id = f.managed_host().await;
	let host = &f.manager.hosts().await.unwrap()[0];
	assert_eq!((host.name.as_str(), host.port, host.managed, host.max_databases), ("Local", 1, true, Some(5)));
	assert!(matches!(f.manager.remove_host(id).await, Err(CommonError::Conflict(_))));
	f.manager.sync_managed_host(Some("mysql://admin:other@10.0.0.2/?name=Local")).await.unwrap();
	let hosts = f.manager.hosts().await.unwrap();
	assert_eq!((hosts.len(), hosts[0].id, hosts[0].host.as_str()), (1, id, "10.0.0.2"));
	f.manager.sync_managed_host(None).await.unwrap();
	assert!(!f.manager.hosts().await.unwrap()[0].managed);
	f.manager.remove_host(id).await.unwrap();
	assert!(f.manager.hosts().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_host_with_databases_cannot_be_removed() {
	let f = fixture(None).await;
	let id = f.managed_host().await;
	f.manager.sync_managed_host(None).await.unwrap();
	f.insert_database(id, "s1_a").await;
	assert_eq!(f.manager.hosts().await.unwrap()[0].databases, 1);
	assert!(matches!(f.manager.remove_host(id).await, Err(CommonError::Conflict(_))));
}

#[tokio::test]
async fn creating_respects_the_server_limit_before_contacting_the_host() {
	let f = fixture(None).await;
	let id = f.managed_host().await;
	f.manager.set_limit(f.instance, Some(0)).await.unwrap();
	assert!(matches!(f.manager.create(f.instance, request(id)).await, Err(CommonError::Conflict(_))));
	f.manager.set_limit(f.instance, Some(1)).await.unwrap();
	assert!(matches!(f.manager.create(f.instance, request(id)).await, Err(CommonError::Unavailable(_))));
	assert!(f.manager.overview(f.instance).await.unwrap().databases.is_empty());
}

#[tokio::test]
async fn overview_shows_credentials_and_connection_details() {
	let f = fixture(None).await;
	let id = f.managed_host().await;
	f.insert_database(id, "s1_a").await;
	let overview = f.manager.overview(f.instance).await.unwrap();
	let database = &overview.databases[0];
	assert_eq!(database.password, "pw");
	assert_eq!(database.jdbc_url, "jdbc:mysql://127.0.0.1:1/s1_a");
	assert!(database.dumped_at.is_none());
	assert!(overview.hosts[0].available);
	assert!(matches!(f.manager.rotate(f.instance, database.id).await, Err(CommonError::Unavailable(_))));
	assert!(matches!(f.manager.remove(f.instance, database.id, false).await, Err(CommonError::Unavailable(_))));
	f.manager.remove(f.instance, database.id, true).await.unwrap();
	assert!(f.manager.overview(f.instance).await.unwrap().databases.is_empty());
}

#[tokio::test]
async fn removing_a_server_reports_what_its_host_kept() {
	let f = fixture(None).await;
	let id = f.managed_host().await;
	f.insert_database(id, "s1_a").await;
	let failures = f.manager.remove_all(f.instance).await.unwrap();
	assert_eq!(failures.len(), 1);
	assert!(failures[0].starts_with("s1_a: database host Local"));
}

#[tokio::test]
async fn new_hosts_need_a_password_and_a_reachable_server() {
	let f = fixture(None).await;
	let mut input = HostInput {
		name: "Main".into(),
		host: "127.0.0.1".into(),
		port: Some(1),
		username: "root".into(),
		password: None,
		public_host: None,
		max_databases: None,
	};
	assert!(matches!(f.manager.add_host(input.clone()).await, Err(CommonError::Invalid(_))));
	input.password = Some("secret".into());
	assert!(matches!(f.manager.add_host(input).await, Err(CommonError::Unavailable(_))));
	assert!(f.manager.hosts().await.unwrap().is_empty());
}
