mod bedrock;
mod buildtools;
mod bungeecord;
mod cache;
mod checksum;
mod custom;
mod fabric;
mod fill;
mod forge;
mod forge_legacy;
mod http;
pub mod import;
mod process;
mod progress;
mod purpur;
mod retry;
mod vanilla;
mod versions;
mod zlib;

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use obsidian_common::{CommonError, Loader, Result, TaskHandle};

pub use bedrock::{UNSUPPORTED_HOST as BEDROCK_UNSUPPORTED_HOST, bedrock_program, bedrock_supported};
pub use checksum::{Algorithm, Checksum};
pub use http::{fetch_file, fetch_verified, get_json};
pub use progress::Stage;
pub use retry::{http_client, lookup, piston_download, with_retries};
pub use vanilla::version_manifest;
pub use versions::validate_version;

pub const SERVER_JAR: &str = "server.jar";
const EULA_FILE: &str = "eula.txt";
const EULA_CONTENT: &str = "# Accepted through the Obsidian panel\neula=true\n";

#[derive(Debug, Clone)]
pub struct InstallRequest {
	pub mc_version: String,
	pub loader_version: Option<String>,
	pub instance_dir: PathBuf,
	pub java: PathBuf,
	pub cache_dir: PathBuf,
	pub accept_eula: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LaunchSpec {
	/// A native program in the server folder that runs instead of Java, such as Bedrock Dedicated Server.
	pub program: Option<String>,
	pub args: Vec<String>,
}

impl LaunchSpec {
	pub fn jar(name: &str) -> Self {
		Self { program: None, args: vec!["-jar".into(), name.into()] }
	}

	pub fn args_file(path: &str) -> Self {
		Self { program: None, args: vec![format!("@{path}")] }
	}

	pub fn program(name: &str) -> Self {
		Self { program: Some(name.into()), args: Vec::new() }
	}
}

/// Why a version can never be installed, where that is known without a lookup: Mojang published no server before 1.2.5,
/// and Forge is built on Mojang's server.
pub fn never_installable(loader: Loader, mc_version: &str) -> Option<String> {
	match loader {
		Loader::Vanilla | Loader::Forge => vanilla::predates_server(mc_version),
		_ => None,
	}
}

/// A loader build the upstream does not call stable (alpha, beta, experimental) is never picked unless the user names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderBuild {
	pub version: String,
	pub stable: bool,
}

impl LoaderBuild {
	pub fn new(version: impl Into<String>, stable: bool) -> Self {
		Self { version: version.into(), stable }
	}

	pub fn stable(version: impl Into<String>) -> Self {
		Self::new(version, true)
	}
}

#[async_trait]
pub trait ServerLoader: Send + Sync {
	fn kind(&self) -> Loader;
	async fn mc_versions(&self) -> Result<Vec<String>>;
	async fn mc_versions_with_snapshots(&self) -> Result<Vec<String>> {
		self.mc_versions().await
	}
	/// Every build for the Minecraft version, newest first, unstable ones included.
	async fn loader_builds(&self, mc_version: &str) -> Result<Vec<LoaderBuild>>;
	async fn loader_versions(&self, mc_version: &str) -> Result<Vec<String>> {
		Ok(self.loader_builds(mc_version).await?.into_iter().map(|build| build.version).collect())
	}
	/// The Java major version a proxy release needs. Game servers take theirs from Mojang's version manifest instead.
	async fn java_major(&self, _version: &str) -> Result<Option<u8>> {
		Ok(None)
	}
	/// Why a listed Minecraft version cannot be installed, for the few that cannot.
	async fn unavailable(&self, _mc_version: &str) -> Result<Option<String>> {
		Ok(None)
	}
	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec>;
}

pub const LOADER_KINDS: [Loader; 15] = [
	Loader::Vanilla,
	Loader::Fabric,
	Loader::Quilt,
	Loader::Forge,
	Loader::NeoForge,
	Loader::Paper,
	Loader::Purpur,
	Loader::Folia,
	Loader::Spigot,
	Loader::CraftBukkit,
	Loader::Velocity,
	Loader::Waterfall,
	Loader::BungeeCord,
	Loader::Bedrock,
	Loader::Custom,
];

pub fn loader(kind: Loader) -> Arc<dyn ServerLoader> {
	match kind {
		Loader::Vanilla => Arc::new(vanilla::Vanilla),
		Loader::Fabric => Arc::new(fabric::FABRIC),
		Loader::Quilt => Arc::new(fabric::QUILT),
		Loader::Forge => Arc::new(forge::FORGE),
		Loader::NeoForge => Arc::new(forge::NEOFORGE),
		Loader::Paper => Arc::new(fill::PAPER),
		Loader::Purpur => Arc::new(purpur::Purpur),
		Loader::Folia => Arc::new(fill::FOLIA),
		Loader::Spigot => Arc::new(buildtools::SPIGOT),
		Loader::CraftBukkit => Arc::new(buildtools::CRAFTBUKKIT),
		Loader::Velocity => Arc::new(fill::VELOCITY),
		Loader::Waterfall => Arc::new(fill::WATERFALL),
		Loader::BungeeCord => Arc::new(bungeecord::BungeeCord),
		Loader::Bedrock => Arc::new(bedrock::Bedrock),
		Loader::Custom => Arc::new(custom::Custom),
	}
}

pub fn all() -> Vec<Arc<dyn ServerLoader>> {
	LOADER_KINDS.into_iter().map(loader).collect()
}

pub(crate) fn upstream(error: impl Display) -> CommonError {
	CommonError::Other(error.to_string())
}

pub(crate) async fn finalize(request: &InstallRequest, spec: LaunchSpec) -> Result<LaunchSpec> {
	if request.accept_eula {
		accept_eula(&request.instance_dir).await?;
	}
	Ok(spec)
}

pub async fn accept_eula(dir: &Path) -> Result<()> {
	tokio::fs::write(dir.join(EULA_FILE), EULA_CONTENT).await?;
	Ok(())
}

pub(crate) async fn is_file(path: &Path) -> bool {
	tokio::fs::metadata(path).await.is_ok_and(|metadata| metadata.is_file())
}

pub fn unshare_error(error: Arc<CommonError>) -> CommonError {
	Arc::try_unwrap(error).unwrap_or_else(|shared| match &*shared {
		CommonError::NotFound(message) => CommonError::NotFound(message.clone()),
		CommonError::Invalid(message) => CommonError::Invalid(message.clone()),
		CommonError::Conflict(message) => CommonError::Conflict(message.clone()),
		CommonError::NotImplemented(message) => CommonError::NotImplemented(message.clone()),
		CommonError::Unavailable(message) => CommonError::Unavailable(message.clone()),
		other => CommonError::Other(other.to_string()),
	})
}

pub(crate) fn no_stable_build(kind: Loader, mc_version: &str) -> CommonError {
	CommonError::NotFound(format!(
		"{kind} has no stable build for Minecraft {mc_version}; choose one of its unstable builds explicitly"
	))
}
