use std::collections::{BTreeSet, HashMap};
use std::env::consts::{ARCH, OS};
use std::path::{Path, PathBuf};

use futures_util::future::join_all;
use obsidian_common::{CommonError, Result, TaskHandle, Unfinished};
use piston_mc::java::{JavaManifest, JavaRuntime as MojangRuntime, Runtimes};

use crate::temurin;

const PARALLEL_DOWNLOADS: u16 = 20;
const DOWNLOAD_SHARE: f32 = 0.95;

#[cfg(target_os = "macos")]
const EXECUTABLE_RELATIVE: &[&str] = &["jre.bundle/Contents/Home/bin/java", "Contents/Home/bin/java", "bin/java"];
#[cfg(windows)]
const EXECUTABLE_RELATIVE: &[&str] = &["bin/java.exe"];
#[cfg(not(any(target_os = "macos", windows)))]
const EXECUTABLE_RELATIVE: &[&str] = &["bin/java"];

pub async fn install(component: &str, root: &Path, task: Option<&TaskHandle>) -> Result<PathBuf> {
	let manifest = mojang_manifest().await?;
	let mojang = manifest.as_ref().and_then(|manifest| find(manifest, component));
	let staging = Unfinished::new(root.with_extension("part"));
	remove_dir(staging.path()).await?;
	let folder = match mojang {
		Some(runtime) => {
			download(runtime, staging.path(), task).await?;
			staging.path().to_path_buf()
		}
		None => temurin::download(component, staging.path(), task).await?,
	};

	let unpacked = folder.clone();
	let executable = tokio::task::spawn_blocking(move || {
		set_executables(&unpacked)?;
		Ok::<_, std::io::Error>(EXECUTABLE_RELATIVE.iter().find(|relative| unpacked.join(relative).is_file()))
	})
	.await
	.map_err(upstream)??
	.ok_or_else(|| CommonError::Other(format!("java runtime {component} has no executable")))?;
	remove_dir(root).await?;
	tokio::fs::rename(&folder, root).await?;
	Ok(root.join(executable))
}

async fn download(runtime: &MojangRuntime, folder: &Path, task: Option<&TaskHandle>) -> Result<()> {
	obsidian_loaders::piston_download(
		|progress| runtime.install(folder, PARALLEL_DOWNLOADS, Some(progress)),
		|update| {
			if let Some(task) = task {
				let fraction = update.files_downloaded as f32 / update.files_total.max(1) as f32;
				task.progress(fraction * DOWNLOAD_SHARE, "Installing Java runtime");
			}
		},
	)
	.await
}

/// None on platforms Mojang publishes nothing for.
async fn mojang_manifest() -> Result<Option<JavaManifest>> {
	if !has_mojang_runtimes(OS, ARCH) {
		return Ok(None);
	}
	obsidian_loaders::lookup(JavaManifest::fetch).await.map(Some)
}

fn has_mojang_runtimes(os: &str, arch: &str) -> bool {
	matches!((os, arch), ("linux", "x86_64" | "x86") | ("macos", "x86_64" | "aarch64") | ("windows", "x86_64" | "aarch64" | "x86"))
}

fn find<'a>(manifest: &'a JavaManifest, component: &str) -> Option<&'a MojangRuntime> {
	let runtimes = match (OS, ARCH) {
		("linux", "x86_64") => &manifest.linux,
		("linux", "x86") => &manifest.linux_i386,
		("macos", "x86_64") => &manifest.macos,
		("macos", "aarch64") => &manifest.macos_arm64,
		("windows", "x86_64") => &manifest.windows_x64,
		("windows", "aarch64") => &manifest.windows_arm64,
		("windows", "x86") => &manifest.windows_x86,
		_ => return None,
	};
	runtimes.by_component(component)?.first()
}

trait ByComponent {
	fn by_component(&self, component: &str) -> Option<&Vec<MojangRuntime>>;
}

impl ByComponent for Runtimes {
	fn by_component(&self, component: &str) -> Option<&Vec<MojangRuntime>> {
		match component {
			"java-runtime-alpha" => Some(&self.alpha),
			"java-runtime-beta" => Some(&self.beta),
			"java-runtime-gamma" => Some(&self.gamma),
			"java-runtime-delta" => Some(&self.delta),
			"java-runtime-gamma-snapshot" => Some(&self.gamma_snapshot),
			"java-runtime-epsilon" => Some(&self.epsilon),
			"jre-legacy" => Some(&self.legacy),
			_ => None,
		}
	}
}

pub async fn available() -> Result<Vec<(String, String)>> {
	let manifest = mojang_manifest().await?;
	let mojang = |component: &str| manifest.as_ref().and_then(|manifest| find(manifest, component));
	let missing: BTreeSet<u8> =
		crate::COMPONENTS.iter().filter(|component| mojang(component).is_none()).filter_map(|component| temurin::major(component)).collect();
	let fallback: HashMap<u8, String> = join_all(missing.into_iter().map(|major| async move {
		match temurin::latest(major).await {
			Ok(release) => Some((major, release.version().to_owned())),
			Err(error) => {
				tracing::warn!(%error, major, "no Java runtime found for this platform");
				None
			}
		}
	}))
	.await
	.into_iter()
	.flatten()
	.collect();
	let listed: Vec<(String, String)> = crate::COMPONENTS
		.iter()
		.filter_map(|component| {
			let version = match mojang(component) {
				Some(runtime) => runtime.version.name.clone(),
				None => fallback.get(&temurin::major(component)?)?.clone(),
			};
			Some(((*component).to_owned(), version))
		})
		.collect();
	if listed.is_empty() {
		return Err(CommonError::NotFound(format!("a Java runtime for {OS}-{ARCH}")));
	}
	Ok(listed)
}

pub async fn remove_dir(root: &Path) -> Result<()> {
	match tokio::fs::remove_dir_all(root).await {
		Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
		_ => Ok(()),
	}
}

fn upstream(error: impl std::fmt::Display) -> CommonError {
	CommonError::Other(error.to_string())
}

#[cfg(unix)]
fn set_executables(root: &Path) -> std::io::Result<()> {
	use std::os::unix::fs::PermissionsExt;

	for entry in walkdir::WalkDir::new(root).into_iter().filter_map(std::result::Result::ok) {
		if !entry.file_type().is_file() {
			continue;
		}
		let path = entry.path();
		let in_bin = path.parent().and_then(Path::file_name).is_some_and(|name| name == "bin");
		let helper = matches!(entry.file_name().to_str(), Some("jspawnhelper" | "jexec"));
		if in_bin || helper {
			std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
		}
	}
	Ok(())
}

#[cfg(not(unix))]
fn set_executables(_root: &Path) -> std::io::Result<()> {
	Ok(())
}
