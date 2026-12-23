use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use async_trait::async_trait;
use moka::future::Cache;
use obsidian_common::{CommonError, Loader, Result, TaskHandle, Unfinished};
use piston_mc::manifest_v2::{ManifestV2, ReleaseType};
use piston_mc::version_manifest::VersionManifest;

use crate::progress::Stage;
use crate::retry::{lookup, piston_download};
use crate::versions::older_than;
use crate::{InstallRequest, LaunchSpec, LoaderBuild, SERVER_JAR, ServerLoader, cache, finalize, unshare_error, validate_version};

const INDEX_TTL: Duration = Duration::from_secs(15 * 60);
/// The first release Mojang published a server for.
const FIRST_SERVER: &[u64] = &[1, 2, 5];

static INDEX: LazyLock<Cache<(), Arc<ManifestV2>>> =
	LazyLock::new(|| Cache::builder().time_to_live(INDEX_TTL).build());

#[derive(Debug, Clone, Copy)]
pub struct Vanilla;

async fn index() -> Result<Arc<ManifestV2>> {
	INDEX.try_get_with((), async { lookup(ManifestV2::fetch).await.map(Arc::new) }).await.map_err(unshare_error)
}

pub async fn version_manifest(mc_version: &str) -> Result<VersionManifest> {
	validate_version(mc_version)?;
	let index = index().await?;
	lookup(|| index.version(mc_version))
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("minecraft version {mc_version}")))
}

fn no_server(mc_version: &str) -> String {
	format!("Mojang publishes no server for Minecraft {mc_version}. The oldest one is for 1.2.5.")
}

/// Known without asking Mojang, so creating a server can check it at no cost.
pub(crate) fn predates_server(mc_version: &str) -> Option<String> {
	older_than(mc_version, FIRST_SERVER).then(|| no_server(mc_version))
}

/// Why Mojang's server for a version cannot be downloaded, judged from the version list alone.
pub(crate) async fn server_missing(mc_version: &str) -> Result<Option<String>> {
	let index = index().await?;
	if !index.versions.iter().any(|version| version.id == mc_version) {
		return Ok(Some(format!("Mojang lists no Minecraft {mc_version}, so its server cannot be downloaded.")));
	}
	Ok(predates_server(mc_version))
}

pub(crate) async fn download_server(mc_version: &str, target: &Path, stage: Stage<'_>) -> Result<()> {
	if let Some(reason) = server_missing(mc_version).await? {
		return Err(CommonError::Unavailable(reason));
	}
	let version = version_manifest(mc_version).await?;
	if version.downloads.server.is_none() {
		return Err(CommonError::Unavailable(no_server(mc_version)));
	}
	piston_download(
		|progress| version.download_server(target, true, Some(progress)),
		|update| {
			let fraction = update.bytes_downloaded as f32 / update.bytes_to_download.max(1) as f32;
			stage.report(fraction, "Downloading Minecraft server");
		},
	)
	.await
}

#[async_trait]
impl ServerLoader for Vanilla {
	fn kind(&self) -> Loader {
		Loader::Vanilla
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		cache::versions("vanilla:mc".into(), async {
			let index = index().await?;
			Ok(index
				.versions
				.iter()
				.filter(|version| version.release_type == ReleaseType::Release)
				.map(|version| version.id.clone())
				.collect())
		})
		.await
	}

	async fn mc_versions_with_snapshots(&self) -> Result<Vec<String>> {
		cache::versions("vanilla:mc:snapshots".into(), async {
			let index = index().await?;
			Ok(index
				.versions
				.iter()
				.filter(|version| matches!(version.release_type, ReleaseType::Release | ReleaseType::Snapshot))
				.map(|version| version.id.clone())
				.collect())
		})
		.await
	}

	async fn loader_builds(&self, _mc_version: &str) -> Result<Vec<LoaderBuild>> {
		Ok(Vec::new())
	}

	async fn unavailable(&self, mc_version: &str) -> Result<Option<String>> {
		server_missing(mc_version).await
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		tokio::fs::create_dir_all(&request.instance_dir).await?;
		let target = request.instance_dir.join(SERVER_JAR);

		let partial = Unfinished::new(target.with_extension("jar.part"));
		download_server(&request.mc_version, partial.path(), Stage::new(task)).await?;
		partial.commit(&target).await?;

		finalize(request, LaunchSpec::jar(SERVER_JAR)).await
	}
}
