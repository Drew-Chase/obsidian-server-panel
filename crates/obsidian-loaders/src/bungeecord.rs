//! BungeeCord publishes each build as a GitHub release tagged `build/b<number>` with a `BungeeCord.jar` asset. The build is
//! the version, so there are no loader builds.

use async_trait::async_trait;
use obsidian_common::{Loader, Result, TaskHandle};
use serde::Deserialize;

use crate::http::{download, get_json};
use crate::progress::Stage;
use crate::versions::{sort_newest_first, validate_version};
use crate::{InstallRequest, LaunchSpec, LoaderBuild, SERVER_JAR, ServerLoader, cache, finalize};

const RELEASES: &str = "https://api.github.com/repos/SpigotMC/BungeeCord/releases?per_page=50";
const DOWNLOAD: &str = "https://github.com/SpigotMC/BungeeCord/releases/download/build";
const TAG_PREFIX: &str = "build/";
const JAVA_MAJOR: u8 = 21;

#[derive(Debug, Clone, Copy)]
pub struct BungeeCord;

#[derive(Deserialize)]
struct Release {
	tag_name: String,
	#[serde(default)]
	prerelease: bool,
	#[serde(default)]
	draft: bool,
}

fn build_versions(releases: Vec<Release>) -> Vec<String> {
	let mut versions: Vec<String> = releases
		.into_iter()
		.filter(|release| !release.prerelease && !release.draft)
		.filter_map(|release| release.tag_name.strip_prefix(TAG_PREFIX).map(str::to_owned))
		.filter(|version| validate_version(version).is_ok())
		.collect();
	sort_newest_first(&mut versions);
	versions
}

#[async_trait]
impl ServerLoader for BungeeCord {
	fn kind(&self) -> Loader {
		Loader::BungeeCord
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		cache::versions("bungeecord:builds".into(), async { Ok(build_versions(get_json(RELEASES).await?)) }).await
	}

	async fn loader_builds(&self, _mc_version: &str) -> Result<Vec<LoaderBuild>> {
		Ok(Vec::new())
	}

	async fn java_major(&self, _version: &str) -> Result<Option<u8>> {
		Ok(Some(JAVA_MAJOR))
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		validate_version(&request.mc_version)?;
		let url = format!("{DOWNLOAD}/{}/BungeeCord.jar", request.mc_version);
		download(&url, &request.instance_dir.join(SERVER_JAR), Stage::new(task), "Downloading BungeeCord").await?;
		finalize(request, LaunchSpec::jar(SERVER_JAR)).await
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn release_tags_become_build_versions() {
		let releases: Vec<Release> = serde_json::from_str(
			r#"[
				{"tag_name": "build/b2118", "prerelease": false},
				{"tag_name": "build/b2119"},
				{"tag_name": "build/b2120", "prerelease": true},
				{"tag_name": "v1.0"},
				{"tag_name": "build/../x"}
			]"#,
		)
		.unwrap();
		assert_eq!(build_versions(releases), vec!["b2119", "b2118"]);
	}
}
