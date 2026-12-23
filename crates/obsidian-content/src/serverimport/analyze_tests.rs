use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;

use super::analyze::analyze_zip;

const ID: &str = "00000000000000000000000000000001";
const LAUNCH_ARGS: &str = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
	let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
	for (name, bytes) in entries {
		writer.start_file(*name, SimpleFileOptions::default()).unwrap();
		writer.write_all(bytes).unwrap();
	}
	writer.finish().unwrap().into_inner()
}

#[test]
fn a_zip_that_wraps_the_server_in_one_folder_is_read_from_inside_it() {
	let inner = zip(&[("version.json", br#"{"id":"1.20.1"}"#)]);
	let bytes = zip(&[
		("My Server/server.jar", &inner),
		("My Server/mods/a.jar", b"jar"),
		("My Server/install.sh", b"#!/bin/sh\njava -jar server.jar\n"),
		("__MACOSX/My Server/._server.jar", b"finder"),
	]);
	let analysis = analyze_zip(Cursor::new(bytes.clone()), ID).unwrap();
	assert_eq!(analysis.name.as_deref(), Some("My Server"));
	assert_eq!(analysis.mc_version.as_deref(), Some("1.20.1"));
	assert_eq!(analysis.launch_candidates[0].args, ["-jar", "server.jar"]);
	assert!(analysis.report.is_some() && !analysis.bootstrap && analysis.missing.is_empty());

	let dir = tempfile::tempdir().unwrap();
	crate::archive::extract_all(Cursor::new(bytes), dir.path(), None).unwrap();
	assert!(dir.path().join("server.jar").is_file() && dir.path().join("mods/a.jar").is_file());
	assert!(!dir.path().join("My Server").exists() && !dir.path().join("__MACOSX").exists());
}

#[test]
fn a_zip_holding_only_a_server_folder_is_not_unwrapped() {
	let bytes = zip(&[("mods/a.jar", b"jar"), ("mods/b.jar", b"jar")]);
	let dir = tempfile::tempdir().unwrap();
	crate::archive::extract_all(Cursor::new(bytes), dir.path(), None).unwrap();
	assert!(dir.path().join("mods/a.jar").is_file());
}

#[test]
fn an_old_forge_jar_is_a_forge_server_that_can_be_launched() {
	let bytes = zip(&[("minecraftforge-universal-1.6.4-9.11.1.1345.jar", b"jar"), ("minecraft_server.1.6.4.jar", b"jar")]);
	let analysis = analyze_zip(Cursor::new(bytes), ID).unwrap();
	assert_eq!(analysis.loader.as_deref(), Some("forge"));
	assert_eq!(analysis.launch_candidates[0].args, ["-jar", "minecraftforge-universal-1.6.4-9.11.1.1345.jar"]);
	assert_eq!(analysis.mc_version.as_deref(), Some("1.6.4"));
	assert_eq!(analysis.loader_version.as_deref(), Some("9.11.1.1345"));
	assert!(analysis.missing.is_empty());
}

#[test]
fn forge_jar_names_give_the_versions_in_every_spelling() {
	let suffixed = zip(&[("forge-1.7.10-10.13.4.1614-1.7.10-universal.jar", b"jar")]);
	let analysis = analyze_zip(Cursor::new(suffixed), ID).unwrap();
	assert_eq!(analysis.mc_version.as_deref(), Some("1.7.10"));
	assert_eq!(analysis.loader_version.as_deref(), Some("10.13.4.1614"));

	let vanilla_only = zip(&[("minecraft_server.1.5.2.jar", b"jar"), ("forge-notes.jar", b"jar")]);
	let analysis = analyze_zip(Cursor::new(vanilla_only), ID).unwrap();
	assert_eq!(analysis.mc_version.as_deref(), Some("1.5.2"));
	assert_eq!(analysis.loader_version, None);
}

#[test]
fn vanilla_server_jar_gives_its_version_and_a_jar_launch() {
	let inner = zip(&[("version.json", br#"{"id":"1.21.4"}"#)]);
	let bytes = zip(&[("server.jar", &inner)]);
	let analysis = analyze_zip(Cursor::new(bytes), ID).unwrap();
	assert_eq!(analysis.mc_version.as_deref(), Some("1.21.4"));
	assert_eq!(analysis.loader.as_deref(), Some("vanilla"));
	assert_eq!(analysis.launch_candidates.len(), 1);
	assert_eq!(analysis.launch_candidates[0].args, ["-jar", "server.jar"]);
	assert!(analysis.missing.is_empty());
	assert!(!analysis.bootstrap);
}

#[test]
fn neoforge_layout_gives_loader_and_argument_files() {
	let args = format!("libraries/net/neoforged/neoforge/21.1.200/{LAUNCH_ARGS}");
	let server = "libraries/net/minecraft/server/1.21.1/server-1.21.1.jar";
	let bytes = zip(&[(&args, b"" as &[u8]), (server, b"jar")]);
	let analysis = analyze_zip(Cursor::new(bytes), ID).unwrap();
	assert_eq!(analysis.loader.as_deref(), Some("neo_forge"));
	assert_eq!(analysis.loader_version.as_deref(), Some("21.1.200"));
	assert_eq!(analysis.mc_version.as_deref(), Some("1.21.1"));
	assert_eq!(analysis.launch_candidates.len(), 1);
	assert_eq!(analysis.launch_candidates[0].args, [format!("@{args}")]);
	assert!(analysis.missing.is_empty());
}

#[test]
fn curseforge_manifest_gives_name_version_and_loader() {
	let manifest = br#"{"name":"Example Pack","minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47.2.0","primary":true}]}}"#;
	let bytes = zip(&[("manifest.json", manifest), ("run.sh", b"echo hi")]);
	let analysis = analyze_zip(Cursor::new(bytes), ID).unwrap();
	assert_eq!(analysis.name.as_deref(), Some("Example Pack"));
	assert_eq!(analysis.mc_version.as_deref(), Some("1.20.1"));
	assert_eq!(analysis.loader.as_deref(), Some("forge"));
	assert_eq!(analysis.loader_version.as_deref(), Some("47.2.0"));
	assert_eq!(analysis.missing, ["launch"]);
}

#[test]
fn fabric_launcher_is_detected() {
	let bytes = zip(&[("fabric-server-launch.jar", b"jar"), ("fabric-server-launcher.properties", b"x")]);
	let analysis = analyze_zip(Cursor::new(bytes), ID).unwrap();
	assert_eq!(analysis.loader.as_deref(), Some("fabric"));
	assert_eq!(analysis.launch_candidates[0].args, ["-jar", "fabric-server-launch.jar"]);
	assert_eq!(analysis.missing, ["mc_version"]);
}

#[test]
fn bootstrapper_needs_only_the_metadata_it_cannot_provide() {
	let bytes = zip(&[("install.sh", b"curl -L https://example.test/installer -o installer\n"), ("README.md", b"read me")]);
	let analysis = analyze_zip(Cursor::new(bytes), ID).unwrap();
	assert!(analysis.bootstrap);
	assert!(analysis.report.is_some());
	assert_eq!(analysis.missing, ["mc_version", "loader"]);
}
