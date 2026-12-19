use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use obsidian_common::{CommonError, EventBus, Paths, Result, TaskRegistry};
use obsidian_db::Db;
use sha1::{Digest, Sha1};

use super::{FileOrigin, InstallSource, InstallStep, PendingFile, Progress, Tracked, store};
use crate::ContentManager;
use crate::manager::store as mods;
use crate::model::{Project, ProjectVersion, SearchPage, SearchQuery, VersionFilter};
use crate::platform::{ContentPlatform, Kind, Platform};
use crate::tests::seed_instance;

struct Blocked;

#[async_trait]
impl ContentPlatform for Blocked {
	fn id(&self) -> Platform {
		Platform::CurseForge
	}

	fn supports(&self, _kind: Kind) -> bool {
		true
	}

	async fn search(&self, _query: &SearchQuery) -> Result<SearchPage> {
		Ok(SearchPage { total: 0, items: Vec::new() })
	}

	async fn project(&self, _id: &str) -> Result<Project> {
		Err(CommonError::NotFound("project".into()))
	}

	async fn versions(&self, _id: &str, _filter: &VersionFilter) -> Result<Vec<ProjectVersion>> {
		Ok(Vec::new())
	}

	async fn version(&self, project_id: &str, version_id: &str) -> Result<ProjectVersion> {
		Ok(ProjectVersion {
			id: version_id.to_owned(),
			project_id: project_id.to_owned(),
			name: "Blocked".into(),
			version_number: "1".into(),
			mc_versions: Vec::new(),
			loaders: Vec::new(),
			file_name: "blocked-1.0.jar".into(),
			download_url: None,
			sha1: Some(sha1_of(b"blocked")),
			sha256: None,
			published_at: Utc::now(),
			has_server_pack: false,
			channel: "release".into(),
			downloads: 0,
			dependencies: Vec::new(),
		})
	}
}

fn sha1_of(bytes: &[u8]) -> String {
	hex::encode(Sha1::digest(bytes))
}

struct Fixture {
	_dir: tempfile::TempDir,
	db: Db,
	paths: Paths,
	manager: ContentManager,
	instance_id: i64,
}

async fn fixture() -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	let db = Db::open(&paths).await.unwrap();
	let platforms: Vec<Arc<dyn ContentPlatform>> = vec![Arc::new(Blocked)];
	let manager = ContentManager::with_platforms(db.clone(), paths.clone(), TaskRegistry::new(EventBus::default()), platforms);
	let instance_id = seed_instance(&db).await;
	Fixture { _dir: dir, db, paths, manager, instance_id }
}

fn tracked(instance_id: i64, step: InstallStep, files: Vec<PendingFile>) -> Tracked {
	let mut progress = Progress::new(InstallSource::Client, step);
	progress.files = files;
	Tracked {
		instance_id,
		owner: 1,
		platform: Platform::CurseForge,
		project_id: "pack".into(),
		version_id: "1".into(),
		progress,
	}
}

fn curseforge_file(key: usize) -> PendingFile {
	PendingFile::new(
		key,
		format!("CurseForge file {key}"),
		FileOrigin::Platform { platform: Platform::CurseForge, project_id: "238222".into(), version_id: key.to_string() },
		None,
	)
}

#[tokio::test]
async fn a_running_install_refuses_a_second_claim_until_a_restart_stops_it() {
	let fx = fixture().await;
	let pool = fx.db.pool();
	store::insert(pool, &tracked(fx.instance_id, InstallStep::Files, Vec::new())).await.unwrap();

	assert!(matches!(store::claim(pool, fx.instance_id, true).await, Err(CommonError::Conflict(_))));
	assert!(fx.manager.ensure_install_idle(fx.instance_id).await.is_err());
	assert!(matches!(fx.manager.forget_install(fx.instance_id).await, Err(CommonError::Conflict(_))));

	fx.manager.recover_installs().await.unwrap();
	let view = fx.manager.unfinished_install(fx.instance_id).await.unwrap();
	assert!(!view.running && view.resumable);
	assert_eq!(view.step, InstallStep::Files);
	assert!(view.error.is_some_and(|error| error.contains("panel stopped")));

	store::claim(pool, fx.instance_id, true).await.unwrap();
	assert!(fx.manager.unfinished_install(fx.instance_id).await.unwrap().error.is_none());
	store::release(pool, fx.instance_id).await.unwrap();
	fx.manager.forget_install(fx.instance_id).await.unwrap();
	assert!(matches!(fx.manager.unfinished_install(fx.instance_id).await, Err(CommonError::NotFound(_))));
}

#[tokio::test]
async fn deleting_the_server_forgets_its_install() {
	let fx = fixture().await;
	store::insert(fx.db.pool(), &tracked(fx.instance_id, InstallStep::Done, vec![curseforge_file(0)])).await.unwrap();
	sqlx::query("DELETE FROM instances WHERE id = ?").bind(fx.instance_id).execute(fx.db.pool()).await.unwrap();
	assert!(fx.manager.unfinished_installs().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_file_the_author_blocks_is_kept_with_its_name_target_and_checksum() {
	let fx = fixture().await;
	let pool = fx.db.pool();
	let mut install = tracked(fx.instance_id, InstallStep::Done, vec![curseforge_file(0), curseforge_file(1)]);
	store::insert(pool, &install).await.unwrap();
	let directory = fx.paths.instance_dir(fx.instance_id);
	let task = TaskRegistry::new(EventBus::default()).create("test", "test", None);
	let only_second = ["1".to_owned()].into_iter().collect();

	let installed = fx
		.manager
		.fetch_pending(&mut install, &directory, Some(&only_second), &task, (0.0, 1.0))
		.await
		.unwrap();

	assert_eq!(installed, 0);
	let [untouched, blocked] = install.progress.files.as_slice() else { panic!("both files stay missing") };
	assert_eq!(untouched, &curseforge_file(0));
	assert!(blocked.blocked);
	assert_eq!(blocked.label, "blocked-1.0.jar");
	assert_eq!(blocked.target.as_deref(), Some("mods/blocked-1.0.jar"));
	assert_eq!(blocked.sha1.as_deref(), Some(sha1_of(b"blocked").as_str()));
	assert!(blocked.error.as_deref().is_some_and(|error| error.contains("by hand")));
	let saved = fx.manager.unfinished_install(fx.instance_id).await.unwrap();
	assert_eq!(saved.files, install.progress.files);
}

#[tokio::test]
async fn a_supplied_file_must_match_its_checksum_and_finishes_the_install() {
	let fx = fixture().await;
	let pool = fx.db.pool();
	let mut blocked = curseforge_file(0);
	blocked.target = Some("mods/blocked-1.0.jar".into());
	blocked.sha1 = Some(sha1_of(b"blocked"));
	let manual = PendingFile::new(1, "extra.jar".into(), FileOrigin::Manual, None);
	let mut install = tracked(fx.instance_id, InstallStep::Done, vec![blocked, manual]);
	install.progress.files[0].blocked = true;
	store::insert(pool, &install).await.unwrap();
	store::release(pool, fx.instance_id).await.unwrap();

	let wrong = fx.manager.supply_install_file(fx.instance_id, "0", "other.jar", b"other".to_vec()).await;
	assert!(matches!(wrong, Err(CommonError::Invalid(_))));
	assert!(!fx.manager.unfinished_install(fx.instance_id).await.unwrap().running);

	let remaining = fx
		.manager
		.supply_install_file(fx.instance_id, "0", "whatever.jar", b"blocked".to_vec())
		.await
		.unwrap()
		.expect("one file is still missing");
	assert_eq!(remaining.files.len(), 1);
	let mods_dir = fx.paths.instance_dir(fx.instance_id).join("mods");
	assert_eq!(std::fs::read(mods_dir.join("blocked-1.0.jar")).unwrap(), b"blocked");
	let rows = mods::list(pool, fx.instance_id).await.unwrap();
	assert_eq!(rows.len(), 1);
	assert_eq!(rows[0].platform, Some(Platform::CurseForge));
	assert_eq!(rows[0].version_id.as_deref(), Some("0"));

	let done = fx.manager.supply_install_file(fx.instance_id, "1", "mods/.hidden.jar", b"anything".to_vec()).await;
	assert!(done.is_err(), "hidden names are refused");
	let done = fx.manager.supply_install_file(fx.instance_id, "1", "extra.jar", b"anything".to_vec()).await.unwrap();
	assert!(done.is_none());
	assert!(mods_dir.join("extra.jar").is_file());
	assert!(fx.manager.unfinished_installs().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_builder_install_that_stopped_early_cannot_be_resumed() {
	let fx = fixture().await;
	let mut install = tracked(fx.instance_id, InstallStep::Build, Vec::new());
	install.progress.source = InstallSource::Builder;
	store::insert(fx.db.pool(), &install).await.unwrap();
	fx.manager.recover_installs().await.unwrap();
	assert!(!fx.manager.unfinished_install(fx.instance_id).await.unwrap().resumable);
}
