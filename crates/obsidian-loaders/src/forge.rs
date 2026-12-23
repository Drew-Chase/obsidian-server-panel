use std::collections::HashSet;

use async_trait::async_trait;
use obsidian_common::{CommonError, Loader, Result, TaskHandle};
use tokio::process::Command;

use crate::checksum::maven_sidecar;
use crate::http::{download_verified, get_text};
use crate::progress::{Stage, run_observed};
use crate::versions::{neoforge_minecraft_version, parse_maven_versions, sort_newest_first, validate_version};
use crate::zlib;
use crate::{InstallRequest, LaunchSpec, LoaderBuild, ServerLoader, cache, finalize, forge_legacy, is_file, no_stable_build, vanilla};

pub const FORGE: Installer = Installer {
	kind: Loader::Forge,
	repo: "https://maven.minecraftforge.net",
	group: "net/minecraftforge/forge",
	artifact: "forge",
	cache: "forge",
	scheme: Scheme::Forge,
};

pub const NEOFORGE: Installer = Installer {
	kind: Loader::NeoForge,
	repo: "https://maven.neoforged.net/releases",
	group: "net/neoforged/neoforge",
	artifact: "neoforge",
	cache: "neoforge",
	scheme: Scheme::NeoForge,
};

/// NeoForge for 1.20.1 was still published as a fork of Forge, under Forge's names and version scheme.
const NEOFORGE_FORK: Installer = Installer {
	kind: Loader::NeoForge,
	repo: "https://maven.neoforged.net/releases",
	group: "net/neoforged/forge",
	artifact: "forge",
	cache: "neoforge-fork",
	scheme: Scheme::Forge,
};
const NEOFORGE_FORK_MINECRAFT: &str = "1.20.1";

fn is_stable_release(version: &str) -> bool {
	let version = version.to_ascii_lowercase();
	!["alpha", "beta", "snapshot"].iter().any(|marker| version.contains(marker))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scheme {
	Forge,
	NeoForge,
}

#[derive(Debug, Clone, Copy)]
pub struct Installer {
	kind: Loader,
	repo: &'static str,
	group: &'static str,
	artifact: &'static str,
	/// The folder under the installer cache. Forge and the NeoForge fork share an artifact name, so it cannot be that.
	cache: &'static str,
	scheme: Scheme,
}

/// The published build a request means. Packs and imported servers name Forge builds without the Minecraft version in
/// front, and without the suffix some lines carry, as in `1.7.10-10.13.4.1614-1.7.10`.
fn published_build(builds: &[LoaderBuild], mc_version: &str, wanted: &str) -> Option<String> {
	let prefixed = format!("{mc_version}-{wanted}");
	let matches = |build: &&LoaderBuild| {
		let version = build.version.as_str();
		[wanted, prefixed.as_str()].iter().any(|name| version == *name || version.strip_prefix(name).is_some_and(|rest| rest.starts_with('-')))
	};
	builds.iter().find(|build| build.version == wanted).or_else(|| builds.iter().find(matches)).map(|build| build.version.clone())
}

impl Installer {
	fn source_for(self, mc_version: &str) -> Self {
		if self.kind == Loader::NeoForge && mc_version == NEOFORGE_FORK_MINECRAFT { NEOFORGE_FORK } else { self }
	}

	fn minecraft_of(self, version: &str) -> Option<String> {
		match self.scheme {
			Scheme::Forge => version.split_once('-').map(|(mc, _)| mc.to_owned()),
			Scheme::NeoForge => neoforge_minecraft_version(version),
		}
	}

	fn installer_url(self, version: &str) -> String {
		format!("{}/{}/{version}/{}-{version}-installer.jar", self.repo, self.group, self.artifact)
	}

	async fn all_versions(self) -> Result<Vec<String>> {
		let metadata = get_text(&format!("{}/{}/maven-metadata.xml", self.repo, self.group)).await?;
		Ok(parse_maven_versions(&metadata))
	}

	async fn resolve_version(self, request: &InstallRequest) -> Result<String> {
		match &request.loader_version {
			Some(version) => {
				validate_version(version)?;
				let builds = self.loader_builds(&request.mc_version).await?;
				published_build(&builds, &request.mc_version, version)
					.ok_or_else(|| CommonError::NotFound(format!("{} build {version} for Minecraft {}", self.kind, request.mc_version)))
			}
			None => {
				let builds = self.loader_builds(&request.mc_version).await?;
				if builds.is_empty() {
					return Err(CommonError::NotFound(format!("{} build for {}", self.kind, request.mc_version)));
				}
				builds
					.into_iter()
					.find(|build| build.stable)
					.map(|build| build.version)
					.ok_or_else(|| no_stable_build(self.kind, &request.mc_version))
			}
		}
	}

	async fn loader_versions_for(self, mc_version: &str) -> Result<Vec<String>> {
		let mut versions: Vec<String> = self
			.all_versions()
			.await?
			.into_iter()
			.filter(|version| self.minecraft_of(version).as_deref() == Some(mc_version))
			.collect();
		sort_newest_first(&mut versions);
		Ok(versions)
	}

	async fn launch_spec(self, request: &InstallRequest, version: &str) -> Result<LaunchSpec> {
		let args_name = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
		let args_path = format!("libraries/{}/{version}/{args_name}", self.group);
		if is_file(&request.instance_dir.join(&args_path)).await {
			return Ok(LaunchSpec::args_file(&args_path));
		}
		for jar in [
			format!("{}-{version}.jar", self.artifact),
			format!("forge-{version}-universal.jar"),
			format!("minecraftforge-universal-{version}.jar"),
		] {
			if is_file(&request.instance_dir.join(&jar)).await {
				return Ok(LaunchSpec::jar(&jar));
			}
		}
		Err(CommonError::Other(format!("{} installer produced no launch configuration", self.kind)))
	}
}

#[async_trait]
impl ServerLoader for Installer {
	fn kind(&self) -> Loader {
		self.kind
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		let installer = *self;
		cache::versions(format!("{}:mc", self.kind), async move {
			let mut seen = HashSet::new();
			let mut minecraft: Vec<String> = installer
				.all_versions()
				.await?
				.iter()
				.filter_map(|version| installer.minecraft_of(version))
				.collect();
			if installer.kind == Loader::NeoForge {
				minecraft.push(NEOFORGE_FORK_MINECRAFT.to_owned());
			}
			minecraft.retain(|mc| seen.insert(mc.clone()));
			sort_newest_first(&mut minecraft);
			Ok(minecraft)
		})
		.await
	}

	async fn loader_builds(&self, mc_version: &str) -> Result<Vec<LoaderBuild>> {
		validate_version(mc_version)?;
		let installer = self.source_for(mc_version);
		let mc = mc_version.to_owned();
		cache::builds(format!("{}:loader:{mc}", self.kind), async move {
			let versions = installer.loader_versions_for(&mc).await?;
			Ok(versions.into_iter().map(|version| LoaderBuild::new(version.clone(), is_stable_release(&version))).collect())
		})
		.await
	}

	async fn unavailable(&self, mc_version: &str) -> Result<Option<String>> {
		match self.kind {
			Loader::Forge => vanilla::server_missing(mc_version).await,
			_ => Ok(None),
		}
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		validate_version(&request.mc_version)?;
		if let Some(reason) = self.unavailable(&request.mc_version).await? {
			return Err(CommonError::Unavailable(reason));
		}
		let stage = Stage::new(task);
		let version = self.resolve_version(request).await?;
		let source = self.source_for(&request.mc_version);
		if source.scheme == Scheme::Forge && forge_legacy::applies(&request.mc_version) {
			let spec = forge_legacy::install(request, source.repo, source.group, &version, stage).await?;
			return finalize(request, spec).await;
		}

		let installer_jar = request
			.cache_dir
			.join("installers")
			.join(source.cache)
			.join(format!("{version}-installer.jar"));
		if !is_file(&installer_jar).await {
			let url = source.installer_url(&version);
			let checksum = maven_sidecar(&url).await?;
			download_verified(&url, &installer_jar, checksum.as_ref(), stage.part(0.0, 0.4), "Downloading installer").await?;
		}

		tokio::fs::create_dir_all(&request.instance_dir).await?;
		let mut command = Command::new(&request.java);
		command.arg("-jar").arg(&installer_jar).arg("--installServer").current_dir(&request.instance_dir);
		if let Err(error) = run_observed(command, stage.part(0.4, 0.6)).await {
			return Err(zlib::explain_failure(&request.java, error).await);
		}

		if source.scheme == Scheme::Forge && forge_legacy::needs_java_fixer(&request.mc_version, &version) {
			forge_legacy::add_java_fixer(request, stage).await?;
		}
		let spec = source.launch_spec(request, &version).await?;
		finalize(request, spec).await
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn builds(versions: &[&str]) -> Vec<LoaderBuild> {
		versions.iter().map(|version| LoaderBuild::stable(*version)).collect()
	}

	#[test]
	fn a_build_is_found_without_its_minecraft_prefix_or_suffix() {
		let listed = builds(&["1.7.10-10.13.4.1614-1.7.10", "1.7.10-10.13.4.1614", "1.7.10-10.13.2.1291", "1.7.10-10.13.0.1150"]);
		assert_eq!(published_build(&listed, "1.7.10", "1.7.10-10.13.4.1614").as_deref(), Some("1.7.10-10.13.4.1614"));
		let listed = builds(&["1.7.10-10.13.4.1614-1.7.10", "1.7.10-10.13.2.1291", "1.7.2-10.12.2.1161-mc172"]);
		assert_eq!(published_build(&listed, "1.7.10", "10.13.4.1614").as_deref(), Some("1.7.10-10.13.4.1614-1.7.10"));
		assert_eq!(published_build(&listed, "1.7.10", "1.7.10-10.13.4.1614").as_deref(), Some("1.7.10-10.13.4.1614-1.7.10"));
		assert_eq!(published_build(&listed, "1.7.10", "10.13.2.1291").as_deref(), Some("1.7.10-10.13.2.1291"));
		assert_eq!(published_build(&listed, "1.7.2", "10.12.2.1161").as_deref(), Some("1.7.2-10.12.2.1161-mc172"));
	}

	#[test]
	fn a_build_that_only_shares_its_first_digits_is_not_taken() {
		let listed = builds(&["1.12.2-14.23.5.2860", "1.12.2-14.23.5.28"]);
		assert_eq!(published_build(&listed, "1.12.2", "14.23.5.286"), None);
		assert_eq!(published_build(&listed, "1.12.2", "14.23.5.28").as_deref(), Some("1.12.2-14.23.5.28"));
	}

	#[test]
	fn neoforge_for_1_20_1_comes_from_the_forge_fork() {
		assert_eq!(NEOFORGE.source_for("1.20.1").group, "net/neoforged/forge");
		assert_eq!(NEOFORGE.source_for("1.20.2").group, "net/neoforged/neoforge");
		assert_eq!(FORGE.source_for("1.20.1").group, "net/minecraftforge/forge");
		assert_eq!(NEOFORGE_FORK.minecraft_of("1.20.1-47.1.106").as_deref(), Some("1.20.1"));
	}
}
