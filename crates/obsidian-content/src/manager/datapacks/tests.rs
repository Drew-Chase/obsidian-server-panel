use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::Path;

use fastnbt::Value;
use flate2::Compression;
use flate2::write::GzEncoder;
use obsidian_common::{EventBus, Paths, TaskRegistry};
use obsidian_db::Db;
use zip::write::SimpleFileOptions;

use super::level::{self, PackLists};
use crate::ContentManager;
use crate::tests::seed_instance;

fn pack_zip(description: &str) -> Vec<u8> {
	let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
	writer.start_file("pack.mcmeta", SimpleFileOptions::default()).unwrap();
	write!(writer, r#"{{"pack":{{"pack_format":48,"description":{description}}}}}"#).unwrap();
	writer.finish().unwrap().into_inner()
}

fn text(items: &[&str]) -> Value {
	Value::List(items.iter().map(|item| Value::String((*item).to_owned())).collect())
}

fn write_level(dir: &Path, enabled: &[&str], disabled: &[&str]) {
	let packs = Value::Compound(HashMap::from([("Enabled".to_owned(), text(enabled)), ("Disabled".to_owned(), text(disabled))]));
	let data = Value::Compound(HashMap::from([
		("DataPacks".to_owned(), packs),
		("LevelName".to_owned(), Value::String("world".into())),
		("RandomSeed".to_owned(), Value::Long(-42)),
		("Version".to_owned(), Value::Compound(HashMap::from([("Id".to_owned(), Value::Int(4189))]))),
	]));
	let root = Value::Compound(HashMap::from([("Data".to_owned(), data)]));
	let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
	encoder.write_all(&fastnbt::to_bytes(&root).unwrap()).unwrap();
	std::fs::write(dir.join("level.dat"), encoder.finish().unwrap()).unwrap();
}

async fn fixture() -> (ContentManager, i64, std::path::PathBuf, tempfile::TempDir) {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	let db = Db::open(&paths).await.unwrap();
	let manager = ContentManager::with_platforms(db.clone(), paths.clone(), TaskRegistry::new(EventBus::default()), Vec::new());
	let instance_id = seed_instance(&db).await;
	let root = paths.instance_dir(instance_id);
	std::fs::create_dir_all(root.join("world/datapacks")).unwrap();
	(manager, instance_id, root, dir)
}

fn names(list: &super::DataPackList) -> Vec<&str> {
	list.packs.iter().map(|pack| pack.filename.as_str()).collect()
}

#[test]
fn arrange_refills_only_the_file_slots() {
	let mut lists = PackLists {
		enabled: vec!["vanilla".into(), "file/a.zip".into(), "fabric".into(), "file/b.zip".into(), "file/gone.zip".into()],
		disabled: vec![],
	};
	lists.arrange(&["file/b.zip".into(), "file/c.zip".into(), "file/a.zip".into()]);
	assert_eq!(lists.enabled, ["vanilla", "file/b.zip", "fabric", "file/c.zip", "file/a.zip"]);
}

#[test]
fn enabling_and_disabling_move_a_pack_between_lists() {
	let mut lists = PackLists { enabled: vec!["vanilla".into()], disabled: vec!["file/a.zip".into()] };
	lists.enable("file/a.zip");
	assert_eq!(lists.enabled, ["vanilla", "file/a.zip"]);
	assert!(lists.disabled.is_empty());
	lists.disable("file/a.zip");
	assert_eq!(lists.enabled, ["vanilla"]);
	assert_eq!(lists.disabled, ["file/a.zip"]);
}

#[test]
fn level_dat_edits_keep_every_other_tag_and_save_the_old_file() {
	let dir = tempfile::tempdir().unwrap();
	write_level(dir.path(), &["vanilla", "file/a.zip"], &[]);
	let before = std::fs::read(dir.path().join("level.dat")).unwrap();
	level::update(dir.path(), |lists| lists.disable("file/a.zip")).unwrap();
	let lists = level::read(dir.path()).unwrap().unwrap();
	assert_eq!(lists.enabled, ["vanilla"]);
	assert_eq!(lists.disabled, ["file/a.zip"]);
	assert_eq!(std::fs::read(dir.path().join("level.dat_old")).unwrap(), before);
	assert!(!dir.path().join("level.dat.obsidian").exists());

	let raw = std::fs::read(dir.path().join("level.dat")).unwrap();
	let mut nbt = Vec::new();
	std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&raw[..]), &mut nbt).unwrap();
	let root: Value = fastnbt::from_bytes(&nbt).unwrap();
	let Value::Compound(root) = root else { panic!("root") };
	let Some(Value::Compound(data)) = root.get("Data") else { panic!("data") };
	assert_eq!(data.get("RandomSeed"), Some(&Value::Long(-42)));
	assert_eq!(data.get("LevelName"), Some(&Value::String("world".into())));
}

#[test]
fn a_missing_or_damaged_level_dat_reads_as_unordered() {
	let dir = tempfile::tempdir().unwrap();
	assert!(level::read(dir.path()).unwrap().is_none());
	std::fs::write(dir.path().join("level.dat"), b"not nbt").unwrap();
	assert!(level::read(dir.path()).is_err());
	assert!(level::update(dir.path(), |_| {}).is_err());
	assert_eq!(std::fs::read(dir.path().join("level.dat")).unwrap(), b"not nbt");
}

#[tokio::test]
async fn packs_list_with_their_description_and_the_saved_order() {
	let (manager, id, root, _guard) = fixture().await;
	let packs = root.join("world/datapacks");
	std::fs::write(packs.join("a.zip"), pack_zip(r#""§aFirst""#)).unwrap();
	std::fs::write(packs.join("b.zip"), pack_zip(r#"{"text":"Second"}"#)).unwrap();
	std::fs::write(packs.join("c.zip"), pack_zip(r#"[{"text":"Thi"},"rd"]"#)).unwrap();
	std::fs::write(packs.join("notes.txt"), "x").unwrap();
	std::fs::create_dir_all(packs.join("folder")).unwrap();
	std::fs::write(packs.join("folder/pack.mcmeta"), r#"{"pack":{"pack_format":10,"description":"Loose"}}"#).unwrap();
	std::fs::create_dir_all(packs.join("empty")).unwrap();
	write_level(&root.join("world"), &["vanilla", "file/b.zip", "file/a.zip"], &["file/c.zip"]);

	let list = manager.datapacks(false, id, "world").await.unwrap();
	assert!(list.ordered && list.current && !list.locked);
	assert_eq!(names(&list), ["folder", "a.zip", "b.zip", "c.zip"]);
	let a = &list.packs[1];
	assert_eq!(a.description.as_deref(), Some("First"));
	assert_eq!(a.pack_format, Some(48));
	assert_eq!(a.name, "a");
	assert!(list.packs[0].folder && list.packs[0].enabled);
	assert!(!list.packs[3].enabled);
	assert_eq!(list.packs[3].description.as_deref(), Some("Third"));
}

#[tokio::test]
async fn reordering_rewrites_level_dat_and_refuses_while_running() {
	let (manager, id, root, _guard) = fixture().await;
	let packs = root.join("world/datapacks");
	for name in ["a.zip", "b.zip"] {
		std::fs::write(packs.join(name), pack_zip(r#""x""#)).unwrap();
	}
	let top_down = vec!["a.zip".to_owned(), "b.zip".to_owned()];
	assert!(manager.set_datapack_order(false, id, "world", &top_down).await.is_err());
	write_level(&root.join("world"), &["vanilla", "file/a.zip", "file/b.zip"], &[]);
	assert!(manager.set_datapack_order(true, id, "world", &top_down).await.is_err());
	assert!(manager.set_datapack_order(false, id, "world", &["a.zip".to_owned()]).await.is_err());

	manager.set_datapack_order(false, id, "world", &top_down).await.unwrap();
	let lists = level::read(&root.join("world")).unwrap().unwrap();
	assert_eq!(lists.enabled, ["vanilla", "file/b.zip", "file/a.zip"]);
	assert_eq!(names(&manager.datapacks(false, id, "world").await.unwrap()), ["a.zip", "b.zip"]);
}

#[tokio::test]
async fn toggling_uses_level_dat_when_it_exists_and_a_rename_otherwise() {
	let (manager, id, root, _guard) = fixture().await;
	let packs = root.join("world/datapacks");
	std::fs::write(packs.join("a.zip"), pack_zip(r#""x""#)).unwrap();

	manager.set_datapack_enabled(false, id, "world", "a.zip", false).await.unwrap();
	assert!(packs.join("a.zip.disabled").exists());
	assert!(!manager.datapacks(false, id, "world").await.unwrap().packs[0].enabled);

	write_level(&root.join("world"), &["vanilla"], &[]);
	manager.set_datapack_enabled(false, id, "world", "a.zip.disabled", true).await.unwrap();
	assert!(packs.join("a.zip").exists());
	assert_eq!(level::read(&root.join("world")).unwrap().unwrap().enabled, ["vanilla", "file/a.zip"]);

	manager.set_datapack_enabled(false, id, "world", "a.zip", false).await.unwrap();
	assert!(packs.join("a.zip").exists());
	let list = manager.datapacks(false, id, "world").await.unwrap();
	assert!(!list.packs[0].enabled);
	assert!(manager.set_datapack_enabled(true, id, "world", "a.zip", true).await.is_err());
}

#[tokio::test]
async fn upload_validates_and_remove_cleans_row_file_and_level_dat() {
	let (manager, id, root, _guard) = fixture().await;
	write_level(&root.join("world"), &["vanilla"], &[]);
	assert!(manager.upload_datapack(id, "world", "bad.zip", b"nope".to_vec()).await.is_err());
	let empty = zip::ZipWriter::new(Cursor::new(Vec::new())).finish().unwrap().into_inner();
	assert!(manager.upload_datapack(id, "world", "empty.zip", empty).await.is_err());
	assert!(manager.upload_datapack(id, "world", "x.jar", pack_zip(r#""x""#)).await.is_err());

	manager.upload_datapack(id, "world", "good.zip", pack_zip(r#""x""#)).await.unwrap();
	let list = manager.datapacks(false, id, "world").await.unwrap();
	assert_eq!(names(&list), ["good.zip"]);
	assert!(list.packs[0].content_id.is_some());
	assert!(manager.upload_datapack(id, "world", "good.zip", pack_zip(r#""x""#)).await.is_err());

	manager.set_datapack_enabled(false, id, "world", "good.zip", true).await.unwrap();
	manager.remove_datapack(false, id, "world", "good.zip").await.unwrap();
	assert!(!root.join("world/datapacks/good.zip").exists());
	assert!(level::read(&root.join("world")).unwrap().unwrap().enabled == ["vanilla"]);
	assert!(manager.datapacks(false, id, "world").await.unwrap().packs.is_empty());
	assert!(manager.remove_datapack(false, id, "world", "../world").await.is_err());
}

#[tokio::test]
async fn other_worlds_are_managed_as_raw_files() {
	let (manager, id, root, _guard) = fixture().await;
	std::fs::create_dir_all(root.join("lobby/datapacks")).unwrap();
	std::fs::write(root.join("lobby/level.dat"), b"x").unwrap();
	std::fs::create_dir_all(root.join("world_nether")).unwrap();
	std::fs::write(root.join("world_nether/level.dat"), b"x").unwrap();
	std::fs::create_dir_all(root.join("logs")).unwrap();

	let worlds = manager.worlds(id).await.unwrap();
	let listed: Vec<(&str, bool)> = worlds.iter().map(|world| (world.name.as_str(), world.current)).collect();
	assert_eq!(listed, [("world", true), ("lobby", false)]);

	manager.upload_datapack(id, "lobby", "extra.zip", pack_zip(r#""x""#)).await.unwrap();
	let list = manager.datapacks(true, id, "lobby").await.unwrap();
	assert_eq!(names(&list), ["extra.zip"]);
	assert!(!list.current && !list.locked && list.packs[0].content_id.is_none());
	assert!(manager.list(id).await.unwrap().is_empty());
	assert!(manager.datapacks(false, id, "missing").await.is_err());
	assert!(manager.datapacks(false, id, "../etc").await.is_err());

	manager.remove_datapack(true, id, "lobby", "extra.zip").await.unwrap();
	assert!(manager.datapacks(false, id, "lobby").await.unwrap().packs.is_empty());
}

#[tokio::test]
async fn a_pack_with_a_disabled_twin_is_refused() {
	let (manager, id, root, _guard) = fixture().await;
	std::fs::create_dir_all(root.join("lobby/datapacks")).unwrap();
	std::fs::write(root.join("lobby/level.dat"), b"x").unwrap();
	for world in ["world", "lobby"] {
		std::fs::write(root.join(world).join("datapacks/a.zip.disabled"), pack_zip(r#""x""#)).unwrap();
		assert!(manager.upload_datapack(id, world, "a.zip", pack_zip(r#""x""#)).await.is_err());
		assert!(!root.join(world).join("datapacks/a.zip").exists());
	}
}
