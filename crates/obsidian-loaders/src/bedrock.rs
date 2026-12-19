//! Bedrock Dedicated Server. Mojang publishes the newest release for Linux and Windows on x86-64 through its download
//! links API, and older releases under the same URL pattern, which lists nothing. The zip unpacks into the server folder
//! next to the files the owner edits, so an update keeps those.

use std::fs::File;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use obsidian_common::unpack::{self, Limits, Unpacker};
use obsidian_common::{ByteProgress, CommonError, Loader, Result, TaskHandle};
use serde::Deserialize;
use zip::ZipArchive;

use crate::http::{download, get_json};
use crate::progress::Stage;
use crate::versions::validate_version;
use crate::{InstallRequest, LaunchSpec, LoaderBuild, ServerLoader, cache, is_file, upstream};

const LINKS: &str = "https://net-secondary.web.minecraft-services.net/api/v1.0/download/links";
const DOWNLOADS: &str = "https://www.minecraft.net/bedrockdedicatedserver";
const ARCHIVE_PREFIX: &str = "bedrock-server-";
/// Files the owner edits. An update leaves them as they are when they already exist.
const KEPT_FILES: [&str; 3] = ["server.properties", "allowlist.json", "permissions.json"];
const KEPT_FOLDER: &str = "config/";
pub const UNSUPPORTED_HOST: &str = "Bedrock Dedicated Server runs only on Linux and Windows on x86-64";

#[derive(Debug, Clone, Copy)]
pub struct Bedrock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Platform {
	download_type: &'static str,
	folder: &'static str,
	program: &'static str,
}

const LINUX: Platform = Platform { download_type: "serverBedrockLinux", folder: "bin-linux", program: "bedrock_server" };
const WINDOWS: Platform = Platform { download_type: "serverBedrockWindows", folder: "bin-win", program: "bedrock_server.exe" };

fn host_platform() -> Option<Platform> {
	match (std::env::consts::OS, std::env::consts::ARCH) {
		("linux", "x86_64") => Some(LINUX),
		("windows", "x86_64") => Some(WINDOWS),
		_ => None,
	}
}

/// Whether Bedrock Dedicated Server can run on this host.
pub fn bedrock_supported() -> bool {
	host_platform().is_some()
}

/// The program a Bedrock server folder starts, relative to the folder.
pub fn bedrock_program() -> &'static str {
	host_platform().unwrap_or(LINUX).program
}

#[derive(Deserialize)]
struct LinksResponse {
	result: Links,
}

#[derive(Deserialize)]
struct Links {
	links: Vec<Link>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
	download_type: String,
	download_url: String,
}

fn archive_version(url: &str) -> Option<String> {
	let name = url.rsplit('/').next()?;
	let version = name.strip_prefix(ARCHIVE_PREFIX)?.strip_suffix(".zip")?;
	validate_bedrock_version(version).ok().map(|()| version.to_owned())
}

fn latest_release(links: &Links, platform: Platform) -> Option<String> {
	links.links.iter().find(|link| link.download_type == platform.download_type).and_then(|link| archive_version(&link.download_url))
}

fn validate_bedrock_version(version: &str) -> Result<()> {
	validate_version(version)?;
	if version.split('.').count() < 3 || !version.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())) {
		return Err(CommonError::Invalid(format!("'{version}' is not a Bedrock version such as 1.21.50.07")));
	}
	Ok(())
}

fn archive_url(platform: Platform, version: &str) -> String {
	format!("{DOWNLOADS}/{}/{ARCHIVE_PREFIX}{version}.zip", platform.folder)
}

fn kept(name: &str, destination: &Path) -> bool {
	(KEPT_FILES.contains(&name) || name.starts_with(KEPT_FOLDER)) && destination.exists()
}

fn unpack(archive: &Path, target: &Path, task: Option<&TaskHandle>) -> Result<usize> {
	let mut zip = ZipArchive::new(File::open(archive)?)
		.map_err(|error| CommonError::Other(format!("the Bedrock server archive is damaged: {error}")))?;
	let picks: Vec<(usize, PathBuf)> = unpack::zip_names(&mut zip)?
		.into_iter()
		.filter(|entry| entry.is_dir || !kept(&entry.name.to_string_lossy().replace('\\', "/"), &target.join(&entry.name)))
		.map(|entry| (entry.index, target.join(entry.name)))
		.collect();
	let mut unpacker = Unpacker::new(target, Limits::default())?;
	if let Some(task) = task {
		let mut total = 0u64;
		for (index, _) in &picks {
			total = total.saturating_add(zip.by_index_raw(*index).map_err(upstream)?.size());
		}
		unpacker = unpacker.reporting(ByteProgress::new(task, total).within(0.85, 1.0));
	}
	unpack::unpack_zip(&mut zip, &picks, unpacker)
}

#[cfg(unix)]
fn make_executable(program: &Path) -> Result<()> {
	use std::os::unix::fs::PermissionsExt;
	let mut permissions = std::fs::metadata(program)?.permissions();
	permissions.set_mode(permissions.mode() | 0o755);
	std::fs::set_permissions(program, permissions)?;
	Ok(())
}

#[cfg(not(unix))]
fn make_executable(_program: &Path) -> Result<()> {
	Ok(())
}

fn cached_archive(cache_dir: &Path, platform: Platform, version: &str) -> PathBuf {
	cache_dir.join("bedrock").join(format!("{}-{ARCHIVE_PREFIX}{version}.zip", platform.folder))
}

#[async_trait]
impl ServerLoader for Bedrock {
	fn kind(&self) -> Loader {
		Loader::Bedrock
	}

	async fn mc_versions(&self) -> Result<Vec<String>> {
		cache::versions("bedrock:latest".into(), async {
			let links: LinksResponse = get_json(LINKS).await?;
			let latest = latest_release(&links.result, host_platform().unwrap_or(LINUX))
				.ok_or_else(|| CommonError::Unavailable("Mojang's download list names no Bedrock Dedicated Server release".into()))?;
			Ok(vec![latest])
		})
		.await
	}

	async fn loader_builds(&self, _mc_version: &str) -> Result<Vec<LoaderBuild>> {
		Ok(Vec::new())
	}

	async fn install(&self, request: &InstallRequest, task: &TaskHandle) -> Result<LaunchSpec> {
		let platform = host_platform().ok_or_else(|| CommonError::NotImplemented(UNSUPPORTED_HOST.into()))?;
		validate_bedrock_version(&request.mc_version)?;
		let archive = cached_archive(&request.cache_dir, platform, &request.mc_version);
		if !is_file(&archive).await {
			let label = format!("Downloading Bedrock Dedicated Server {}", request.mc_version);
			download(&archive_url(platform, &request.mc_version), &archive, Stage::new(task).part(0.05, 0.8), &label).await?;
		}
		let target = request.instance_dir.clone();
		let program = target.join(platform.program);
		let task = task.clone();
		tokio::task::spawn_blocking(move || {
			unpack(&archive, &target, Some(&task))?;
			make_executable(&program)
		})
		.await
		.map_err(upstream)??;
		Ok(LaunchSpec::program(platform.program))
	}
}

#[cfg(test)]
mod tests {
	use std::io::Write;

	use super::*;

	#[test]
	fn the_newest_release_comes_from_the_platform_link() {
		let links: LinksResponse = serde_json::from_str(
			r#"{"result":{"links":[
				{"downloadType":"serverBedrockWindows","downloadUrl":"https://www.minecraft.net/bedrockdedicatedserver/bin-win/bedrock-server-1.26.71.1.zip"},
				{"downloadType":"serverBedrockLinux","downloadUrl":"https://www.minecraft.net/bedrockdedicatedserver/bin-linux/bedrock-server-1.26.70.2.zip"},
				{"downloadType":"serverBedrockPreviewLinux","downloadUrl":"https://www.minecraft.net/bedrockdedicatedserver/bin-linux-preview/bedrock-server-1.27.0.22.zip"},
				{"downloadType":"serverJar","downloadUrl":"https://piston-data.mojang.com/v1/objects/abc/server.jar"}
			]}}"#,
		)
		.unwrap();
		assert_eq!(latest_release(&links.result, LINUX).as_deref(), Some("1.26.70.2"));
		assert_eq!(latest_release(&links.result, WINDOWS).as_deref(), Some("1.26.71.1"));
	}

	#[test]
	fn versions_are_dotted_numbers() {
		assert!(validate_bedrock_version("1.21.50.07").is_ok());
		for bad in ["1.21", "1.21.x.1", "../1.2.3", "1..2.3", ""] {
			assert!(validate_bedrock_version(bad).is_err(), "{bad}");
		}
		assert_eq!(archive_url(LINUX, "1.21.50.07"), "https://www.minecraft.net/bedrockdedicatedserver/bin-linux/bedrock-server-1.21.50.07.zip");
	}

	#[test]
	fn an_update_keeps_the_files_the_owner_edits() {
		let dir = tempfile::tempdir().unwrap();
		let archive = dir.path().join("server.zip");
		let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
		let options = zip::write::SimpleFileOptions::default();
		for (name, body) in [
			("server.properties", "server-name=Default"),
			("allowlist.json", "[]"),
			("bedrock_server", "new program"),
			("config/default/permissions.json", "{}"),
			("resource_packs/vanilla/manifest.json", "{\"new\":true}"),
		] {
			zip.start_file(name, options).unwrap();
			zip.write_all(body.as_bytes()).unwrap();
		}
		zip.finish().unwrap();
		let target = dir.path().join("server");
		std::fs::create_dir_all(target.join("config/default")).unwrap();
		std::fs::write(target.join("server.properties"), "server-name=Mine").unwrap();
		std::fs::write(target.join("config/default/permissions.json"), "{\"mine\":1}").unwrap();
		std::fs::write(target.join("bedrock_server"), "old program").unwrap();
		unpack(&archive, &target, None).unwrap();
		let read = |name: &str| std::fs::read_to_string(target.join(name)).unwrap();
		assert_eq!(read("server.properties"), "server-name=Mine");
		assert_eq!(read("config/default/permissions.json"), "{\"mine\":1}");
		assert_eq!(read("allowlist.json"), "[]");
		assert_eq!(read("bedrock_server"), "new program");
		assert_eq!(read("resource_packs/vanilla/manifest.json"), "{\"new\":true}");
	}
}
