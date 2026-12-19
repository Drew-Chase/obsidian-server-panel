use async_trait::async_trait;
use obsidian_common::{CommonError, Loader, Result, TaskHandle};
use serde::Deserialize;

use crate::checksum::{Algorithm, Checksum};
use crate::http::{download_verified, get_json};
use crate::progress::Stage;
use crate::versions::{sort_newest_first, validate_version};
use crate::{InstallRequest, LaunchSpec, LoaderBuild, SERVER_JAR, ServerLoader, cache, finalize};

const API: &str = "https://api.purpurmc.org/v2/purpur";

#[derive(Debug, Clone, Copy)]
pub struct Purpur;

#[derive(Deserialize)]
struct Project {
	versions: Vec<String>,
}

#[derive(Deserialize)]
struct VersionInfo {
	builds: Builds,
}

#[derive(Deserialize)]
struct Builds {
	all: Vec<String>,
}

#[derive(Deserialize)]
struct BuildInfo {
	build: String,
	result: String,
	md5: Option<String>,
}

#[async_trait]
impl ServerLoader for Purpur {
	fn kind(&self) -> Loader {
		Loader::Purpur
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		cache::versions("purpur:mc".into(), async {
			let project: Project = get_json(API).await?;
			let mut versions = project.versions;
			sort_newest_first(&mut versions);
			Ok(versions)
		})
		.await
	}

	async fn loader_builds(&self, mc_version: &str) -> Result<Vec<LoaderBuild>> {
		validate_version(mc_version)?;
		let mc = mc_version.to_owned();
		cache::builds(format!("purpur:build:{mc}"), async move {
			let info: VersionInfo = get_json(&format!("{API}/{mc}")).await?;
			let mut builds = info.builds.all;
			sort_newest_first(&mut builds);
			Ok(builds.into_iter().map(LoaderBuild::stable).collect())
		})
		.await
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		validate_version(&request.mc_version)?;
		let stage = Stage::new(task);
		let wanted = match &request.loader_version {
			Some(build) => {
				validate_version(build)?;
				build.as_str()
			}
			None => "latest",
		};
		let info: BuildInfo = get_json(&format!("{API}/{}/{wanted}", request.mc_version)).await?;
		if !info.result.eq_ignore_ascii_case("success") {
			return Err(CommonError::Invalid(format!("Purpur build {} did not compile upstream, choose another build", info.build)));
		}
		validate_version(&info.build)?;
		let checksum = info.md5.as_deref().map(|digest| Checksum::new(Algorithm::Md5, digest)).transpose()?;
		if checksum.is_none() {
			tracing::warn!(build = info.build, "purpur publishes no checksum for this build, so it is not verified");
		}
		let url = format!("{API}/{}/{}/download", request.mc_version, info.build);
		download_verified(&url, &request.instance_dir.join(SERVER_JAR), checksum.as_ref(), stage, "Downloading Purpur").await?;
		finalize(request, LaunchSpec::jar(SERVER_JAR)).await
	}
}
