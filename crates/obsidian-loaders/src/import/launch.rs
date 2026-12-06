use std::path::Path;

use obsidian_common::Result;

use crate::{LaunchSpec, is_file};

const ARGS_GROUPS: [&str; 2] = ["net/neoforged/neoforge", "net/minecraftforge/forge"];
const SERVER_JARS: [&str; 3] = ["server.jar", "fabric-server-launch.jar", "quilt-server-launch.jar"];

pub async fn detect_launch(dir: &Path) -> Result<Option<LaunchSpec>> {
	let args_name = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
	for group in ARGS_GROUPS {
		if let Some(version) = newest_version(dir, group, args_name).await? {
			return Ok(Some(LaunchSpec::args_file(&format!("libraries/{group}/{version}/{args_name}"))));
		}
	}
	for jar in SERVER_JARS {
		if is_file(&dir.join(jar)).await {
			return Ok(Some(LaunchSpec::jar(jar)));
		}
	}
	Ok(None)
}

async fn newest_version(dir: &Path, group: &str, args_name: &str) -> Result<Option<String>> {
	let Ok(mut entries) = tokio::fs::read_dir(dir.join("libraries").join(group)).await else {
		return Ok(None);
	};
	let mut versions = Vec::new();
	while let Some(entry) = entries.next_entry().await? {
		let name = entry.file_name().to_string_lossy().into_owned();
		if is_file(&entry.path().join(args_name)).await {
			versions.push(name);
		}
	}
	versions.sort_by_key(|version| version_key(version));
	Ok(versions.pop())
}

fn version_key(version: &str) -> Vec<u64> {
	version
		.split(|c: char| !c.is_ascii_digit())
		.filter_map(|part| part.parse().ok())
		.collect()
}
