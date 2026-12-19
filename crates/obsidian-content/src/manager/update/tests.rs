use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use obsidian_common::{EventBus, Paths, TaskRegistry};
use obsidian_db::Db;

use super::ServerActivity;
use super::apply::Fetched;
use crate::ContentManager;
use crate::manager::{NewRecord, store};
use crate::model::{InstalledContent, ReleaseChannel};
use crate::platform::{Kind, Platform};

struct Switch(AtomicBool);

impl ServerActivity for Switch {
	fn is_active(&self, _instance_id: i64) -> bool {
		self.0.load(Ordering::SeqCst)
	}
}

struct Fixture {
	_dir: tempfile::TempDir,
	manager: ContentManager,
	running: Arc<Switch>,
	instance_id: i64,
	mod_id: i64,
	mods: PathBuf,
}

impl Fixture {
	async fn new() -> Self {
		let dir = tempfile::tempdir().unwrap();
		let paths = Paths::new(dir.path()).unwrap();
		let db = Db::open(&paths).await.unwrap();
		let manager = ContentManager::with_platforms(db.clone(), paths.clone(), TaskRegistry::new(EventBus::default()), Vec::new());
		let running = Arc::new(Switch(AtomicBool::new(false)));
		manager.set_server_activity(running.clone());
		let instance_id = crate::tests::seed_instance(&db).await;
		let mods = paths.instance_dir(instance_id).join("mods");
		tokio::fs::create_dir_all(&mods).await.unwrap();
		tokio::fs::write(mods.join("sodium-1.jar"), b"one").await.unwrap();
		let record = NewRecord {
			instance_id,
			filename: "sodium-1.jar",
			project_id: Some("sodium"),
			version_id: Some("v1"),
			platform: Some(Platform::Modrinth),
			kind: Kind::Mod,
			icon: None,
		};
		let mod_id = store::insert(db.pool(), &record).await.unwrap();
		Self { _dir: dir, manager, running, instance_id, mod_id, mods }
	}

	fn running(&self, running: bool) {
		self.running.0.store(running, Ordering::SeqCst);
	}

	async fn commit(&self, file_name: &str, version_id: &str, bytes: &[u8]) -> InstalledContent {
		let fetched = Fetched { file_name, version_id, bytes, icon: None };
		self.manager.commit_version(self.instance_id, self.mod_id, fetched).await.unwrap()
	}

	fn read(&self, name: &str) -> Option<Vec<u8>> {
		std::fs::read(self.mods.join(name)).ok()
	}
}

#[tokio::test]
async fn an_update_while_stopped_keeps_the_old_file_for_undo() {
	let fixture = Fixture::new().await;
	let updated = fixture.commit("sodium-2.jar", "v2", b"two").await;
	assert_eq!(updated.filename, "sodium-2.jar");
	assert_eq!(updated.version_id.as_deref(), Some("v2"));
	assert!(updated.staged.is_none());
	let previous = updated.previous.as_ref().unwrap();
	assert_eq!((previous.filename.as_str(), previous.version_id.as_deref()), ("sodium-1.jar", Some("v1")));
	assert_eq!(fixture.read("sodium-1.jar"), None);
	assert_eq!(fixture.read("sodium-2.jar").as_deref(), Some(&b"two"[..]));

	let reverted = fixture.manager.undo(fixture.instance_id, fixture.mod_id).await.unwrap();
	assert_eq!(reverted.filename, "sodium-1.jar");
	assert_eq!(reverted.version_id.as_deref(), Some("v1"));
	assert!(reverted.previous.is_none());
	assert_eq!(fixture.read("sodium-1.jar").as_deref(), Some(&b"one"[..]));
	assert_eq!(fixture.read("sodium-2.jar"), None);
	assert!(fixture.manager.undo(fixture.instance_id, fixture.mod_id).await.is_err());
}

#[tokio::test]
async fn an_update_while_running_waits_for_the_next_start() {
	let fixture = Fixture::new().await;
	fixture.running(true);
	let staged = fixture.commit("sodium-2.jar", "v2", b"two").await;
	assert_eq!(staged.filename, "sodium-1.jar");
	let change = staged.staged.as_ref().unwrap();
	assert_eq!((change.filename.as_str(), change.version_id.as_deref(), change.revert), ("sodium-2.jar", Some("v2"), false));
	assert_eq!(fixture.read("sodium-1.jar").as_deref(), Some(&b"one"[..]));
	assert_eq!(fixture.read("sodium-2.jar"), None);

	fixture.manager.toggle(fixture.instance_id, "sodium-1.jar", false).await.unwrap();
	let report = fixture.manager.apply_staged(fixture.instance_id).await.unwrap();
	assert_eq!(report.applied, ["sodium-2.jar.disabled"]);
	assert!(report.failed.is_empty());
	assert_eq!(fixture.read("sodium-2.jar.disabled").as_deref(), Some(&b"two"[..]));
	let applied = fixture.manager.get(fixture.instance_id, fixture.mod_id).await.unwrap();
	assert!(!applied.enabled);
	assert!(applied.staged.is_none());
	assert_eq!(applied.previous.unwrap().filename, "sodium-1.jar");
}

#[tokio::test]
async fn undo_while_running_is_staged_and_can_be_cancelled() {
	let fixture = Fixture::new().await;
	fixture.commit("sodium-2.jar", "v2", b"two").await;
	fixture.running(true);
	let pending = fixture.manager.undo(fixture.instance_id, fixture.mod_id).await.unwrap();
	assert!(pending.staged.as_ref().is_some_and(|change| change.revert));
	assert_eq!(fixture.read("sodium-2.jar").as_deref(), Some(&b"two"[..]));

	let cancelled = fixture.manager.undo(fixture.instance_id, fixture.mod_id).await.unwrap();
	assert!(cancelled.staged.is_none());
	assert!(cancelled.previous.is_some());

	fixture.manager.undo(fixture.instance_id, fixture.mod_id).await.unwrap();
	assert!(fixture.manager.apply_staged_now(fixture.instance_id).await.is_err());
	fixture.running(false);
	fixture.manager.apply_staged_now(fixture.instance_id).await.unwrap();
	assert_eq!(fixture.read("sodium-1.jar").as_deref(), Some(&b"one"[..]));
	assert_eq!(fixture.read("sodium-2.jar"), None);
}

#[tokio::test]
async fn a_newer_staged_update_replaces_the_older_one() {
	let fixture = Fixture::new().await;
	fixture.running(true);
	fixture.commit("sodium-2.jar", "v2", b"two").await;
	fixture.commit("sodium-3.jar", "v3", b"three").await;
	fixture.running(false);
	let report = fixture.manager.apply_staged(fixture.instance_id).await.unwrap();
	assert_eq!(report.applied, ["sodium-3.jar"]);
	assert_eq!(fixture.read("sodium-3.jar").as_deref(), Some(&b"three"[..]));
	assert_eq!(fixture.read("sodium-2.jar"), None);
}

#[tokio::test]
async fn discarding_staged_changes_leaves_the_files_alone() {
	let fixture = Fixture::new().await;
	fixture.running(true);
	fixture.commit("sodium-2.jar", "v2", b"two").await;
	fixture.manager.discard_staged(fixture.instance_id).await.unwrap();
	let item = fixture.manager.get(fixture.instance_id, fixture.mod_id).await.unwrap();
	assert!(item.staged.is_none());
	assert_eq!(fixture.manager.apply_staged(fixture.instance_id).await.unwrap().applied.len(), 0);
	assert_eq!(fixture.read("sodium-1.jar").as_deref(), Some(&b"one"[..]));
}

#[tokio::test]
async fn pins_and_channels_are_stored() {
	let fixture = Fixture::new().await;
	let pinned = fixture.manager.set_pinned(fixture.instance_id, fixture.mod_id, true).await.unwrap();
	assert!(pinned.pinned);
	assert!(fixture.manager.updates(fixture.instance_id).await.unwrap().is_empty());
	assert_eq!(fixture.manager.settings(fixture.instance_id).await.unwrap().channel, ReleaseChannel::Release);
	let settings = crate::model::ContentSettings { channel: ReleaseChannel::Beta };
	fixture.manager.set_settings(fixture.instance_id, settings).await.unwrap();
	assert_eq!(fixture.manager.settings(fixture.instance_id).await.unwrap().channel, ReleaseChannel::Beta);
}
