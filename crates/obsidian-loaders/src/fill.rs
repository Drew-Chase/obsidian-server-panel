//! PaperMC's Fill API serves Paper, Folia, Velocity and Waterfall the same way: versions grouped by family, builds per
//! version, a `server:default` download with a SHA-256, and the minimum Java version per version.

use std::collections::HashMap;

use async_trait::async_trait;
use obsidian_common::{CommonError, Loader, Result, TaskHandle};
use serde::Deserialize;

use crate::checksum::{Algorithm, Checksum};
use crate::http::{download_verified, get_json};
use crate::progress::Stage;
use crate::versions::{sort_newest_first, validate_version};
use crate::{InstallRequest, LaunchSpec, LoaderBuild, SERVER_JAR, ServerLoader, cache, finalize, no_stable_build};

const API: &str = "https://fill.papermc.io/v3/projects";
const SERVER_DOWNLOAD: &str = "server:default";

#[derive(Debug, Clone, Copy)]
pub struct Fill {
	kind: Loader,
	project: &'static str,
	label: &'static str,
	/// Paper and Folia name pre-releases `1.21.5-pre1`. Proxies put a `-SNAPSHOT` suffix on every development version.
	releases_only: bool,
}

pub const PAPER: Fill = Fill { kind: Loader::Paper, project: "paper", label: "Paper", releases_only: true };
pub const FOLIA: Fill = Fill { kind: Loader::Folia, project: "folia", label: "Folia", releases_only: true };
pub const VELOCITY: Fill = Fill { kind: Loader::Velocity, project: "velocity", label: "Velocity", releases_only: false };
pub const WATERFALL: Fill = Fill { kind: Loader::Waterfall, project: "waterfall", label: "Waterfall", releases_only: false };

#[derive(Deserialize)]
struct Project {
	versions: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct VersionDetail {
	version: VersionInfo,
}

#[derive(Deserialize)]
struct VersionInfo {
	java: Option<JavaInfo>,
}

#[derive(Deserialize)]
struct JavaInfo {
	version: JavaVersion,
}

#[derive(Deserialize)]
struct JavaVersion {
	minimum: u8,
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

	fn server_download(&self, label: &str, version: &str) -> Result<&Download> {
		self.downloads
			.get(SERVER_DOWNLOAD)
			.ok_or_else(|| CommonError::NotFound(format!("{label} server download for {version}")))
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

impl Fill {
	fn url(&self, path: &str) -> String {
		format!("{API}/{}{path}", self.project)
	}

	async fn builds_newest_first(&self, version: &str) -> Result<Vec<Build>> {
		let mut builds: Vec<Build> = get_json(&self.url(&format!("/versions/{version}/builds"))).await?;
		builds.sort_by_key(|build| std::cmp::Reverse(build.id));
		Ok(builds)
	}
}

fn listed_versions(project: Project, releases_only: bool) -> Vec<String> {
	let mut versions: Vec<String> =
		project.versions.into_values().flatten().filter(|version| !releases_only || !version.contains('-')).collect();
	sort_newest_first(&mut versions);
	versions
}

#[async_trait]
impl ServerLoader for Fill {
	fn kind(&self) -> Loader {
		self.kind
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		let releases_only = self.releases_only;
		let url = self.url("");
		cache::versions(format!("{}:mc", self.project), async move {
			let project: Project = get_json(&url).await?;
			Ok(listed_versions(project, releases_only))
		})
		.await
	}

	async fn loader_builds(&self, mc_version: &str) -> Result<Vec<LoaderBuild>> {
		validate_version(mc_version)?;
		let fill = *self;
		let version = mc_version.to_owned();
		cache::builds(format!("{}:build:{version}", self.project), async move {
			let builds = fill.builds_newest_first(&version).await?;
			Ok(builds.iter().map(|build| LoaderBuild::new(build.id.to_string(), build.is_stable())).collect())
		})
		.await
	}

	async fn java_major(&self, version: &str) -> Result<Option<u8>> {
		validate_version(version)?;
		let detail: VersionDetail = get_json(&self.url(&format!("/versions/{version}"))).await?;
		Ok(detail.version.java.map(|java| java.version.minimum))
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		validate_version(&request.mc_version)?;
		let stage = Stage::new(task);
		let build = match &request.loader_version {
			Some(build) => {
				validate_version(build)?;
				get_json(&self.url(&format!("/versions/{}/builds/{build}", request.mc_version))).await?
			}
			None => self
				.builds_newest_first(&request.mc_version)
				.await?
				.into_iter()
				.find(Build::is_stable)
				.ok_or_else(|| no_stable_build(self.kind, &request.mc_version))?,
		};
		let server = build.server_download(self.label, &request.mc_version)?;
		let checksum = server.checksum()?;
		if checksum.is_none() {
			tracing::warn!(build = build.id, project = self.project, "Fill publishes no checksum for this build, so it is not verified");
		}
		let label = format!("Downloading {}", self.label);
		download_verified(&server.url, &request.instance_dir.join(SERVER_JAR), checksum.as_ref(), stage, &label).await?;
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
		let published = builds[0].server_download("Paper", "1.21.4").unwrap().checksum().unwrap();
		assert_eq!(published.unwrap().digest(), "5ee4f542f628a14c644410b08c94ea42e772ef4d29fe92973636b6813d4eaffc");
		assert!(builds[2].server_download("Paper", "1.21.4").unwrap().checksum().unwrap().is_none());
	}

	#[test]
	fn proxies_keep_snapshot_versions_and_servers_drop_pre_releases() {
		let project = || -> Project {
			serde_json::from_str(r#"{"versions": {"4.0.0": ["4.4.1", "4.4.1-SNAPSHOT"], "3.0.0": ["3.5.0", "3.6.0-SNAPSHOT"]}}"#).unwrap()
		};
		assert_eq!(listed_versions(project(), false), vec!["4.4.1", "4.4.1-SNAPSHOT", "3.6.0-SNAPSHOT", "3.5.0"]);
		assert_eq!(listed_versions(project(), true), vec!["4.4.1", "3.5.0"]);
	}

	#[test]
	fn the_minimum_java_version_is_read() {
		let detail: VersionDetail =
			serde_json::from_str(r#"{"version":{"id":"4.4.1","java":{"version":{"minimum":25},"flags":{"recommended":[]}}},"builds":[1]}"#).unwrap();
		assert_eq!(detail.version.java.map(|java| java.version.minimum), Some(25));
	}

	#[test]
	fn a_malformed_published_checksum_is_an_error() {
		let download = Download { url: String::new(), checksums: Some(Checksums { sha256: Some("nope".into()) }) };
		assert!(download.checksum().is_err());
	}
}
