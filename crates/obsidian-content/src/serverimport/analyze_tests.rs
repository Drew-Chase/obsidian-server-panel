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
