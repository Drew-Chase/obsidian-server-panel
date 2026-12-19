//! BungeeCord publishes each build as a GitHub release tagged `build/b<number>` with a `BungeeCord.jar` asset. The build is
//! the version, so there are no loader builds.

use async_trait::async_trait;
use obsidian_common::{CommonError, Loader, Result, TaskHandle};
use serde::Deserialize;

use crate::checksum::Checksum;
use crate::http::{download_verified, get_json};
use crate::progress::Stage;
use crate::versions::{sort_newest_first, validate_version};
use crate::{InstallRequest, LaunchSpec, LoaderBuild, SERVER_JAR, ServerLoader, cache, finalize};

const RELEASES: &str = "https://api.github.com/repos/SpigotMC/BungeeCord/releases?per_page=50";
const RELEASE_BY_TAG: &str = "https://api.github.com/repos/SpigotMC/BungeeCord/releases/tags/build";
const JAR: &str = "BungeeCord.jar";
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

#[derive(Deserialize)]
struct BuildRelease {
	assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
	name: String,
	browser_download_url: String,
	digest: Option<String>,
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
		let release: BuildRelease = get_json(&format!("{RELEASE_BY_TAG}/{}", request.mc_version)).await?;
		let asset = release
			.assets
			.into_iter()
			.find(|asset| asset.name == JAR)
			.ok_or_else(|| CommonError::NotFound(format!("BungeeCord {} has no {JAR}", request.mc_version)))?;
		let checksum = asset.digest.as_deref().map(Checksum::parse_prefixed).transpose()?;
		if checksum.is_none() {
			tracing::warn!(build = %request.mc_version, "GitHub publishes no checksum for this BungeeCord build, so it is not verified");
		}
		let destination = request.instance_dir.join(SERVER_JAR);
		download_verified(&asset.browser_download_url, &destination, checksum.as_ref(), Stage::new(task), "Downloading BungeeCord").await?;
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

	#[test]
	fn the_jar_digest_comes_from_the_release_asset() {
		let release: BuildRelease = serde_json::from_str(
			r#"{"assets": [{"name": "BungeeCord.jar", "browser_download_url": "https://example.test/BungeeCord.jar",
				"digest": "sha256:3c5465b7800e6be44837450d57684c2f48c9fcb8f30be168d57b9f128704bfbb"}]}"#,
		)
		.unwrap();
		let digest = release.assets[0].digest.as_deref().map(Checksum::parse_prefixed).transpose().unwrap();
		assert_eq!(digest.unwrap().digest(), "3c5465b7800e6be44837450d57684c2f48c9fcb8f30be168d57b9f128704bfbb");
	}
}
