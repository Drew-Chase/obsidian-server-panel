//! Eclipse Temurin builds, for platforms where Mojang publishes no Java runtime. Mojang has none for Linux on ARM64, and
//! lacks the older versions for macOS and Windows on ARM64.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, TaskHandle};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const API: &str = "https://api.adoptium.net/v3/assets/latest";
const DOWNLOAD_SHARE: f32 = 0.9;
const ARCHIVE_NAME: &str = "archive";
const FILES_NAME: &str = "files";

#[derive(Debug, Deserialize)]
pub struct Release {
	binary: Binary,
	version: Version,
}

#[derive(Debug, Deserialize)]
struct Binary {
	package: Package,
}

#[derive(Debug, Deserialize)]
struct Package {
	name: String,
	link: String,
	checksum: String,
}

#[derive(Debug, Deserialize)]
struct Version {
	openjdk_version: String,
}

impl Release {
	pub fn version(&self) -> &str {
		&self.version.openjdk_version
	}
}

/// Temurin never released a Java 16 runtime, and Minecraft 1.17 also runs on 17.
pub fn major(component: &str) -> Option<u8> {
	match component {
		"jre-legacy" => Some(8),
		"java-runtime-alpha" | "java-runtime-beta" | "java-runtime-gamma" | "java-runtime-gamma-snapshot" => Some(17),
		"java-runtime-delta" => Some(21),
		"java-runtime-epsilon" => Some(25),
		_ => None,
	}
}

fn os_name(os: &str) -> &str {
	if os == "macos" { "mac" } else { os }
}

/// macOS and Windows on ARM64 also run x64 builds, through Rosetta and the built-in emulation.
fn architectures(os: &str, arch: &str) -> &'static [&'static str] {
	match (os, arch) {
		("macos" | "windows", "aarch64") => &["aarch64", "x64"],
		(_, "aarch64") => &["aarch64"],
		(_, "x86_64") => &["x64"],
		(_, "x86") => &["x86"],
		(_, "arm") => &["arm"],
		_ => &[],
	}
}

pub async fn latest(major: u8) -> Result<Release> {
	let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
	for architecture in architectures(os, arch) {
		let url = format!("{API}/{major}/hotspot?architecture={architecture}&image_type=jre&os={}&vendor=eclipse", os_name(os));
		let releases: Vec<Release> = obsidian_loaders::get_json(&url).await?;
		if let Some(release) = releases.into_iter().next() {
			return Ok(release);
		}
	}
	Err(CommonError::NotFound(format!("a Java {major} runtime for {os}-{arch}")))
}

/// Downloads into `staging` and returns the unpacked runtime's folder inside it.
pub async fn download(component: &str, staging: &Path, task: Option<&TaskHandle>) -> Result<PathBuf> {
	let major = major(component).ok_or_else(|| CommonError::NotFound(format!("java runtime {component}")))?;
	let Package { name, link, checksum } = latest(major).await?.binary.package;
	let archive = staging.join(ARCHIVE_NAME);
	obsidian_loaders::fetch_file(&link, &archive, |fraction| {
		if let Some(task) = task {
			task.progress(fraction * DOWNLOAD_SHARE, "Downloading Java runtime");
		}
	})
	.await?;
	let files = staging.join(FILES_NAME);
	tokio::task::spawn_blocking(move || {
		verify(&archive, &checksum)?;
		unpack(&archive, &files, name.ends_with(".zip"))
	})
	.await
	.map_err(|error| CommonError::Other(error.to_string()))?
}

fn verify(archive: &Path, checksum: &str) -> Result<()> {
	let mut hasher = Sha256::new();
	let mut reader = BufReader::new(File::open(archive)?);
	loop {
		let read = reader.fill_buf()?;
		if read.is_empty() {
			break;
		}
		hasher.update(read);
		let length = read.len();
		reader.consume(length);
	}
	if hex::encode(hasher.finalize()).eq_ignore_ascii_case(checksum) {
		Ok(())
	} else {
		Err(CommonError::Other("the downloaded Java runtime failed checksum verification".into()))
	}
}

fn unpack(archive: &Path, files: &Path, zipped: bool) -> Result<PathBuf> {
	std::fs::create_dir_all(files)?;
	let source = BufReader::new(File::open(archive)?);
	if zipped {
		let mut zip = zip::ZipArchive::new(source).map_err(unreadable)?;
		zip.extract(files).map_err(unreadable)?;
	} else {
		tar::Archive::new(flate2::bufread::GzDecoder::new(source)).unpack(files)?;
	}
	let folders: Vec<PathBuf> = std::fs::read_dir(files)?
		.filter_map(|entry| Some(entry.ok()?.path()))
		.filter(|path| path.is_dir())
		.collect();
	match folders.as_slice() {
		[folder] => Ok(folder.clone()),
		_ => Err(CommonError::Other("the Java runtime archive has an unexpected layout".into())),
	}
}

fn unreadable(error: zip::result::ZipError) -> CommonError {
	CommonError::Other(format!("the Java runtime archive can't be read: {error}"))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_component_has_a_version() {
		assert!(crate::COMPONENTS.iter().all(|component| major(component).is_some()));
		assert_eq!(major("minecraft-java-exe"), None);
	}

	#[test]
	fn only_desktops_fall_back_to_emulation() {
		assert_eq!(architectures("linux", "aarch64"), ["aarch64"]);
		assert_eq!(architectures("macos", "aarch64"), ["aarch64", "x64"]);
		assert!(architectures("linux", "mips").is_empty());
	}

	#[test]
	fn unpacks_the_single_top_folder_and_checks_the_hash() {
		let dir = tempfile::tempdir().unwrap();
		let archive = dir.path().join("archive");
		let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(File::create(&archive).unwrap(), flate2::Compression::fast()));
		let mut header = tar::Header::new_gnu();
		header.set_size(4);
		header.set_mode(0o755);
		tar.append_data(&mut header, "jdk-21-jre/bin/java", &b"java"[..]).unwrap();
		tar.into_inner().unwrap().finish().unwrap();

		let folder = unpack(&archive, &dir.path().join("files"), false).unwrap();
		assert_eq!(std::fs::read(folder.join("bin/java")).unwrap(), b"java");
		let checksum = hex::encode(Sha256::digest(std::fs::read(&archive).unwrap()));
		verify(&archive, &checksum).unwrap();
		assert!(verify(&archive, &"0".repeat(64)).is_err());
	}
}
