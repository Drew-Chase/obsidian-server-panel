use std::collections::HashMap;

use async_trait::async_trait;
use obsidian_common::{CommonError, Loader, Result, TaskHandle};
use serde::Deserialize;

use crate::checksum::{Algorithm, Checksum};
use crate::http::{download_verified, get_json};
use crate::progress::Stage;
use crate::versions::{sort_newest_first, validate_version};
use crate::{InstallRequest, LaunchSpec, LoaderBuild, SERVER_JAR, ServerLoader, cache, finalize, no_stable_build};

const API: &str = "https://fill.papermc.io/v3/projects/paper";
const SERVER_DOWNLOAD: &str = "server:default";

#[derive(Debug, Clone, Copy)]
pub struct Paper;

#[derive(Deserialize)]
struct Project {
	versions: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct Build {
	id: u64,
	#[serde(default)]
	channel: String,
	#[serde(default)]
	downloads: HashMap<String, Download>,
}

#[derive(Deserialize)]
struct Download {
	url: String,
	checksums: Option<Checksums>,
}

#[derive(Deserialize)]
struct Checksums {
	sha256: Option<String>,
}

impl Build {
	fn is_stable(&self) -> bool {
		matches!(self.channel.to_ascii_uppercase().as_str(), "STABLE" | "RECOMMENDED")
	}

	fn server_download(&self, mc_version: &str) -> Result<&Download> {
		self.downloads
			.get(SERVER_DOWNLOAD)
			.ok_or_else(|| CommonError::NotFound(format!("paper server download for {mc_version}")))
	}
}

impl Download {
	fn checksum(&self) -> Result<Option<Checksum>> {
		self.checksums
			.as_ref()
			.and_then(|checksums| checksums.sha256.as_deref())
			.map(|digest| Checksum::new(Algorithm::Sha256, digest))
			.transpose()
	}
}

async fn builds_newest_first(mc_version: &str) -> Result<Vec<Build>> {
	let mut builds: Vec<Build> = get_json(&format!("{API}/versions/{mc_version}/builds")).await?;
	builds.sort_by_key(|build| std::cmp::Reverse(build.id));
	Ok(builds)
}

#[async_trait]
impl ServerLoader for Paper {
	fn kind(&self) -> Loader {
		Loader::Paper
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		cache::versions("paper:mc".into(), async {
			let project: Project = get_json(API).await?;
			let mut versions: Vec<String> = project
				.versions
				.into_values()
				.flatten()
				.filter(|version| !version.contains('-'))
				.collect();
			sort_newest_first(&mut versions);
			Ok(versions)
		})
		.await
	}

	async fn loader_builds(&self, mc_version: &str) -> Result<Vec<LoaderBuild>> {
		validate_version(mc_version)?;
		let mc = mc_version.to_owned();
		cache::builds(format!("paper:build:{mc}"), async move {
			let builds = builds_newest_first(&mc).await?;
			Ok(builds.iter().map(|build| LoaderBuild::new(build.id.to_string(), build.is_stable())).collect())
		})
		.await
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		validate_version(&request.mc_version)?;
		let stage = Stage::new(task);
		let build = match &request.loader_version {
			Some(build) => {
				validate_version(build)?;
				get_json(&format!("{API}/versions/{}/builds/{build}", request.mc_version)).await?
			}
			None => builds_newest_first(&request.mc_version)
				.await?
				.into_iter()
				.find(Build::is_stable)
				.ok_or_else(|| no_stable_build(Loader::Paper, &request.mc_version))?,
		};
		let server = build.server_download(&request.mc_version)?;
		let checksum = server.checksum()?;
		if checksum.is_none() {
			tracing::warn!(build = build.id, "paper publishes no checksum for this build, so it is not verified");
		}
		download_verified(&server.url, &request.instance_dir.join(SERVER_JAR), checksum.as_ref(), stage, "Downloading Paper").await?;
		finalize(request, LaunchSpec::jar(SERVER_JAR)).await
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn builds() -> Vec<Build> {
		serde_json::from_str(
			r#"[
				{"id": 5, "channel": "ALPHA", "downloads": {"server:default": {"url": "https://example.test/5.jar", "checksums": {"sha256": "5ee4f542f628a14c644410b08c94ea42e772ef4d29fe92973636b6813d4eaffc"}}}},
				{"id": 4, "channel": "BETA", "downloads": {}},
				{"id": 3, "channel": "STABLE", "downloads": {"server:default": {"url": "https://example.test/3.jar"}}},
				{"id": 2, "channel": "RECOMMENDED", "downloads": {}}
			]"#,
		)
		.unwrap()
	}

	#[test]
	fn only_stable_and_recommended_channels_are_stable() {
		let stable: Vec<u64> = builds().iter().filter(|build| build.is_stable()).map(|build| build.id).collect();
		assert_eq!(stable, vec![3, 2]);
	}

	#[test]
	fn the_published_sha256_is_read_when_present() {
		let builds = builds();
		let published = builds[0].server_download("1.21.4").unwrap().checksum().unwrap();
		assert_eq!(published.unwrap().digest(), "5ee4f542f628a14c644410b08c94ea42e772ef4d29fe92973636b6813d4eaffc");
		assert!(builds[2].server_download("1.21.4").unwrap().checksum().unwrap().is_none());
	}

	#[test]
	fn a_malformed_published_checksum_is_an_error() {
		let download = Download { url: String::new(), checksums: Some(Checksums { sha256: Some("nope".into()) }) };
		assert!(download.checksum().is_err());
	}
}
