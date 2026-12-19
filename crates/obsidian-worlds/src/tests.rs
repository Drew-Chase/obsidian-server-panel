use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use obsidian_common::{EventBus, TaskHandle, TaskRegistry};
use obsidian_instances::read_server_properties;
use serde::Serialize;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::apply::apply;
use crate::archive::{self, Layout};
use crate::manager::{WorldChange, check};
use crate::{level, name, scan};

#[derive(Serialize)]
struct TestLevel {
	#[serde(rename = "Data")]
	data: TestData,
}

#[derive(Serialize)]
struct TestData {
	#[serde(rename = "LevelName")]
	level_name: String,
	#[serde(rename = "LastPlayed")]
	last_played: i64,
	#[serde(rename = "WorldGenSettings")]
	world_gen: TestWorldGen,
	#[serde(rename = "Version")]
	version: TestVersion,
	#[serde(rename = "GameType")]
	game_type: i32,
	hardcore: i8,
}

#[derive(Serialize)]
struct TestWorldGen {
	seed: i64,
}

#[derive(Serialize)]
struct TestVersion {
	#[serde(rename = "Name")]
	name: String,
}

fn level_dat(seed: i64) -> Vec<u8> {
	let nbt = fastnbt::to_bytes(&TestLevel {
		data: TestData {
			level_name: "Test".into(),
			last_played: 1_700_000_000_000,
			world_gen: TestWorldGen { seed },
			version: TestVersion { name: "1.21.4".into() },
			game_type: 1,
			hardcore: 0,
		},
	})
	.unwrap();
	let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
	encoder.write_all(&nbt).unwrap();
	encoder.finish().unwrap()
}

fn write(root: &Path, relative: &str, bytes: &[u8]) {
	let path = root.join(relative);
	fs::create_dir_all(path.parent().unwrap()).unwrap();
	fs::write(path, bytes).unwrap();
}

fn zip_file(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
	let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
	for (name, bytes) in entries {
		writer.start_file(*name, SimpleFileOptions::default()).unwrap();
		writer.write_all(bytes).unwrap();
	}
	let path = dir.join("upload.zip");
	fs::write(&path, writer.finish().unwrap().into_inner()).unwrap();
	path
}

fn task() -> TaskHandle {
	TaskRegistry::new(EventBus::new()).create("world", "test", None)
}

#[test]
fn names_reject_paths_reserved_folders_and_companions() {
	for name in ["My World", "world-2", "skyblock_v1.2"] {
		assert!(name::validate_name(name).is_ok(), "{name}");
	}
	for name in ["", "../world", "a/b", ".hidden", "world.", "mods", "CON", "com1", "world_nether", "x".repeat(65).as_str()] {
		assert!(name::validate_name(name).is_err(), "{name}");
	}
	assert_eq!(name::normalize_seed("  -42 ").unwrap(), "-42");
	assert!(name::normalize_seed("a\nb").is_err());
}

#[test]
fn reads_the_level_summary() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "level.dat", &level_dat(-9_007_199_254_740_993));
	let summary = level::read(&dir.path().join("level.dat")).unwrap();
	assert_eq!(summary.seed.as_deref(), Some("-9007199254740993"));
	assert_eq!(summary.version.as_deref(), Some("1.21.4"));
	assert_eq!(summary.game_mode.as_deref(), Some("creative"));
	assert!(!summary.hardcore);
}

#[test]
fn lists_bukkit_companions_under_their_world() {
	let dir = tempfile::tempdir().unwrap();
	let level = level_dat(1);
	for relative in ["world/level.dat", "world_nether/level.dat", "world_the_end/level.dat", "lobby/level.dat"] {
		write(dir.path(), relative, &level);
	}
	write(dir.path(), "mods/level.txt", b"not a world");
	write(dir.path(), ".obsidian-world-trash/old/level.dat", &level);
	let worlds = scan::worlds(dir.path(), "world").unwrap();
	let names: Vec<_> = worlds.iter().map(|world| world.name.as_str()).collect();
	assert_eq!(names, ["world", "lobby"]);
	assert_eq!(worlds[0].folders, ["world", "world_nether", "world_the_end"]);
	assert!(worlds[0].active && !worlds[1].active);
	assert_eq!(worlds[0].size_bytes, 3 * level.len() as u64);
	assert!(scan::is_world(dir.path(), "lobby"));
	assert!(!scan::is_world(dir.path(), "world_nether"));
	assert!(!scan::is_world(dir.path(), "../lobby") && !scan::is_world(dir.path(), "mods/../lobby"));
	let all: Vec<_> = scan::all_world_folders(dir.path()).unwrap().into_iter().collect();
	assert_eq!(all, ["lobby", "world", "world_nether", "world_the_end"]);
}

#[test]
fn plain_names_stay_inside_the_server_folder() {
	assert!(scan::is_plain("My World"));
	for name in ["", ".", "..", "../world", "a/b", "a\\b", "/world"] {
		assert!(!scan::is_plain(name), "{name}");
	}
}

#[test]
fn finds_the_world_and_its_companions_in_an_archive() {
	let dir = tempfile::tempdir().unwrap();
	let path = zip_file(
		dir.path(),
		&[
			("server/server.properties", b"motd=hi"),
			("server/survival_nether/level.dat", b"n"),
			("server/survival/level.dat", b"w"),
			("server/survival/region/r.0.0.mca", b"r"),
			("server/survival_nether/DIM-1/region/r.0.0.mca", b"n"),
			("server/survival/backup/level.dat", b"old"),
		],
	);
	let mut zip = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
	assert_eq!(
		archive::layout(&mut zip).unwrap(),
		Layout { roots: [Some("server/survival".into()), Some("server/survival_nether".into()), None] }
	);
	let staging = dir.path().join("staging");
	archive::unpack(&path, &staging, |_| {}).unwrap();
	assert_eq!(fs::read(staging.join("world/region/r.0.0.mca")).unwrap(), b"r");
	assert_eq!(fs::read(staging.join("world/backup/level.dat")).unwrap(), b"old");
	assert!(staging.join("nether/DIM-1/region/r.0.0.mca").is_file());
	assert!(!staging.join("world/server.properties").exists());
	assert!(!staging.join("the_end").exists());
}

#[test]
fn unpacks_a_world_zipped_from_inside_its_folder() {
	let dir = tempfile::tempdir().unwrap();
	let path = zip_file(dir.path(), &[("level.dat", b"w"), ("region/r.0.0.mca", b"r")]);
	let staging = dir.path().join("staging");
	archive::unpack(&path, &staging, |_| {}).unwrap();
	assert!(staging.join("world/level.dat").is_file() && staging.join("world/region/r.0.0.mca").is_file());
}

#[test]
fn rejects_an_archive_without_a_world() {
	let dir = tempfile::tempdir().unwrap();
	let path = zip_file(dir.path(), &[("mods/a.jar", b"jar")]);
	assert!(archive::unpack(&path, &dir.path().join("staging"), |_| {}).is_err());
}

#[tokio::test]
async fn reset_deletes_the_active_world_and_sets_the_seed() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "server.properties", b"level-name=world\nlevel-seed=1\n");
	write(dir.path(), "world/level.dat", &level_dat(1));
	write(dir.path(), "world_nether/level.dat", &level_dat(1));
	let outcome = apply(dir.path(), "world", &WorldChange::Reset { seed: " 12345 ".into() }, &task()).await.unwrap();
	assert!(outcome.active_changed);
	assert_eq!(outcome.replaced.as_deref(), Some("world"));
	assert!(!dir.path().join("world").exists() && !dir.path().join("world_nether").exists());
	assert!(!dir.path().join(".obsidian-world-trash").exists());
	let properties = read_server_properties(dir.path()).await.unwrap();
	assert_eq!(properties["level-seed"], "12345");
	assert_eq!(properties["level-name"], "world");
}

#[tokio::test]
async fn import_replaces_a_world_and_activates_it() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "server.properties", b"level-name=world\n");
	write(dir.path(), "skyblock/level.dat", b"old");
	write(dir.path(), "skyblock/stale.txt", b"old");
	let upload = zip_file(dir.path(), &[("Skyblock/level.dat", b"new"), ("Skyblock_the_end/DIM1/x", b"end")]);
	let change = WorldChange::Import { archive: upload, name: "skyblock".into(), replace: true, activate: true };
	let outcome = apply(dir.path(), "world", &change, &task()).await.unwrap();
	assert_eq!(outcome.active, "skyblock");
	assert!(outcome.active_changed);
	assert_eq!(fs::read(dir.path().join("skyblock/level.dat")).unwrap(), b"new");
	assert!(!dir.path().join("skyblock/stale.txt").exists());
	assert!(dir.path().join("skyblock_the_end/DIM1/x").is_file());
	assert!(!dir.path().join(".obsidian-world-import").exists());
	assert_eq!(read_server_properties(dir.path()).await.unwrap()["level-name"], "skyblock");
}

#[tokio::test]
async fn create_and_switch_only_change_properties() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "world/level.dat", b"w");
	let created = WorldChange::Create { name: "fresh".into(), seed: "abc".into() };
	apply(dir.path(), "world", &created, &task()).await.unwrap();
	let properties = read_server_properties(dir.path()).await.unwrap();
	assert_eq!((properties["level-name"].as_str(), properties["level-seed"].as_str()), ("fresh", "abc"));
	assert!(dir.path().join("world/level.dat").is_file());
	apply(dir.path(), "fresh", &WorldChange::Activate { name: "world".into() }, &task()).await.unwrap();
	assert_eq!(read_server_properties(dir.path()).await.unwrap()["level-name"], "world");
}

#[tokio::test]
async fn delete_removes_every_folder_of_the_world() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "old/level.dat", b"w");
	write(dir.path(), "old_the_end/DIM1/x", b"e");
	let outcome = apply(dir.path(), "world", &WorldChange::Delete { name: "old".into() }, &task()).await.unwrap();
	assert!(!outcome.active_changed);
	assert!(!dir.path().join("old").exists() && !dir.path().join("old_the_end").exists());
}

#[tokio::test]
async fn importing_under_the_active_name_changes_the_loaded_world() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "server.properties", b"level-name=world\n");
	let upload = zip_file(dir.path(), &[("level.dat", b"new")]);
	let change = WorldChange::Import { archive: upload, name: "world".into(), replace: false, activate: false };
	let outcome = apply(dir.path(), "world", &change, &task()).await.unwrap();
	assert!(outcome.active_changed && outcome.replaced.is_none());
	assert_eq!(fs::read(dir.path().join("world/level.dat")).unwrap(), b"new");
}

#[tokio::test]
async fn reset_refuses_a_level_name_that_is_not_a_world() {
	let dir = tempfile::tempdir().unwrap();
	write(dir.path(), "mods/a.jar", b"jar");
	assert!(check(dir.path(), "mods", WorldChange::Reset { seed: String::new() }).await.is_err());
	assert!(dir.path().join("mods/a.jar").is_file());
	assert!(check(dir.path(), "world", WorldChange::Reset { seed: String::new() }).await.is_ok());
}
