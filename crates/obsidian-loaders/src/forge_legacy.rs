//! Forge before Minecraft 1.6 has no installer. Its classes are merged into Mojang's server jar, and the libraries FML
//! would fetch at its first start, from a host that no longer exists, are put in `lib/` beforehand. FML checks their
//! SHA-1 itself, so only these exact files work.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, Unfinished};
use zip::{ZipArchive, ZipWriter};

use crate::checksum::{Algorithm, Checksum, maven_sidecar};
use crate::http::download_verified;
use crate::progress::Stage;
use crate::versions::older_than;
use crate::{InstallRequest, LaunchSpec, SERVER_JAR, is_file, upstream, vanilla};

const FIRST_INSTALLER: &[u64] = &[1, 6];
const FIRST_UNIVERSAL: &[u64] = &[1, 3];
const MAVEN_CENTRAL: &str = "https://repo1.maven.org/maven2";
/// Prism Launcher's copy of the files FML's own host served.
const FML_MIRROR: &str = "https://files.prismlauncher.org/fmllibs";
const LIBRARY_FOLDER: &str = "lib";
/// Forge's own coremod that lets FML from before this build start on Java 8, the oldest Java Mojang still ships.
const JAVA_FIXER: &str = "legacyjavafixer-1.0.jar";
const JAVA_FIXER_URL: &str = "https://maven.minecraftforge.net/net/minecraftforge/lex/legacyjavafixer/1.0/legacyjavafixer-1.0.jar";
const JAVA_FIXER_SHA1: &str = "a11b502bef19f49bfc199722b94da5f3d7b470a8";
const FIRST_JAVA_8_BUILD: u64 = 1217;
const LAST_FIXED_MINECRAFT: &str = "1.7.10";
const SIGNATURES: &[u8] = b"META-INF/";

struct Library {
	name: &'static str,
	sha1: &'static str,
	/// Where Maven Central has the same file. The others exist only as FML built them.
	central: Option<&'static str>,
}

const fn library(name: &'static str, sha1: &'static str, central: Option<&'static str>) -> Library {
	Library { name, sha1, central }
}

const ARGO: Library = library("argo-2.25.jar", "bb672829fde76cb163004752b86b0484bd0a7f4b", Some("net/sourceforge/argo/argo/2.25/argo-2.25.jar"));
const GUAVA_12: Library = library("guava-12.0.1.jar", "b8e78b9af7bf45900e14c6f958486b6ca682195f", Some("com/google/guava/guava/12.0.1/guava-12.0.1.jar"));
const ASM_4_0: Library = library("asm-all-4.0.jar", "98308890597acb64047f7e896638e0d98753ae82", None);
const BCPROV_147: Library =
	library("bcprov-jdk15on-147.jar", "b6f5d9926b0afbde9f4dbe3db88c5247be7794bb", Some("org/bouncycastle/bcprov-jdk15on/1.47/bcprov-jdk15on-1.47.jar"));
const ARGO_SMALL: Library = library("argo-small-3.2.jar", "58912ea2858d168c50781f956fa5b59f0f7c6b51", None);
const GUAVA_14: Library = library("guava-14.0-rc3.jar", "931ae21fa8014c3ce686aaa621eae565fefb1a6a", Some("com/google/guava/guava/14.0-rc3/guava-14.0-rc3.jar"));
const ASM_4_1: Library = library("asm-all-4.1.jar", "054986e962b88d8660ae4566475658469595ef58", Some("org/ow2/asm/asm-all/4.1/asm-all-4.1.jar"));
const BCPROV_148: Library =
	library("bcprov-jdk15on-148.jar", "960dea7c9181ba0b17e8bab0c06a43f0a5f04e65", Some("org/bouncycastle/bcprov-jdk15on/1.48/bcprov-jdk15on-1.48.jar"));
const SCALA: Library = library("scala-library.jar", "458d046151ad179c85429ed7420ffb1eaf6ddf85", None);
const NAMES_1_5: Library = library("deobfuscation_data_1.5.zip", "5f7c142d53776f16304c0bbe10542014abad6af8", None);
const NAMES_1_5_1: Library = library("deobfuscation_data_1.5.1.zip", "22e221a0d89516c1f721d6cab056a7e37471d0a6", None);
const NAMES_1_5_2: Library = library("deobfuscation_data_1.5.2.zip", "446e55cd986582c70fcf12cb27bc00114c5adfd9", None);

pub fn applies(mc_version: &str) -> bool {
	older_than(mc_version, FIRST_INSTALLER)
}

/// FML sorted its tweakers in a way Java 8 refuses, until build 1217 for Minecraft 1.7.10.
pub fn needs_java_fixer(mc_version: &str, version: &str) -> bool {
	if mc_version == LAST_FIXED_MINECRAFT {
		return build_number(version).is_some_and(|build| build < FIRST_JAVA_8_BUILD);
	}
	older_than(mc_version, &[1, 7, 10])
}

/// The last number of the Forge part: 1150 in `1.7.10-10.13.0.1150`, 1614 in `1.7.10-10.13.4.1614-1.7.10`.
fn build_number(version: &str) -> Option<u64> {
	version.split('-').nth(1)?.rsplit('.').next()?.parse().ok()
}

pub async fn add_java_fixer(request: &InstallRequest, stage: Stage<'_>) -> Result<()> {
	let cached = request.cache_dir.join("fmllibs").join(JAVA_FIXER);
	if !is_file(&cached).await {
		let checksum = Checksum::new(Algorithm::Sha1, JAVA_FIXER_SHA1)?;
		download_verified(JAVA_FIXER_URL, &cached, Some(&checksum), stage, "Downloading the Java 8 fix").await?;
	}
	let mods = request.instance_dir.join("mods");
	tokio::fs::create_dir_all(&mods).await?;
	tokio::fs::copy(&cached, mods.join(JAVA_FIXER)).await?;
	Ok(())
}

fn libraries(mc_version: &str) -> Vec<&'static Library> {
	let names = match mc_version {
		"1.5" => &NAMES_1_5,
		"1.5.1" => &NAMES_1_5_1,
		_ => &NAMES_1_5_2,
	};
	if !older_than(mc_version, &[1, 5]) {
		vec![&ARGO_SMALL, &GUAVA_14, &ASM_4_1, &BCPROV_148, names, &SCALA]
	} else if !older_than(mc_version, &[1, 4]) {
		vec![&ARGO, &GUAVA_12, &ASM_4_0, &BCPROV_147]
	} else if !older_than(mc_version, FIRST_UNIVERSAL) {
		vec![&ARGO, &GUAVA_12, &ASM_4_0]
	} else {
		Vec::new()
	}
}

/// The server and the client were separate downloads until 1.3 joined them.
fn classifier(mc_version: &str) -> &'static str {
	if older_than(mc_version, FIRST_UNIVERSAL) { "server" } else { "universal" }
}

pub async fn install(request: &InstallRequest, repo: &str, group: &str, version: &str, stage: Stage<'_>) -> Result<LaunchSpec> {
	let mc_version = &request.mc_version;
	tokio::fs::create_dir_all(&request.instance_dir).await?;

	let classifier = classifier(mc_version);
	let forge_zip = request.cache_dir.join("installers").join("forge").join(format!("{version}-{classifier}.zip"));
	if !is_file(&forge_zip).await {
		let url = format!("{repo}/{group}/{version}/forge-{version}-{classifier}.zip");
		let checksum = maven_sidecar(&url).await?;
		download_verified(&url, &forge_zip, checksum.as_ref(), stage.part(0.0, 0.3), "Downloading Forge").await?;
	}

	let vanilla_jar = Unfinished::new(request.instance_dir.join("minecraft_server.jar.part"));
	vanilla::download_server(mc_version, vanilla_jar.path(), stage.part(0.3, 0.3)).await?;

	let wanted = libraries(mc_version);
	for (index, library) in wanted.iter().enumerate() {
		let part = stage.part(0.6 + 0.3 * index as f32 / wanted.len() as f32, 0.3 / wanted.len() as f32);
		let cached = cached_library(&request.cache_dir, library, part).await?;
		let folder = request.instance_dir.join(LIBRARY_FOLDER);
		tokio::fs::create_dir_all(&folder).await?;
		tokio::fs::copy(&cached, folder.join(library.name)).await?;
	}

	stage.report(0.95, "Merging Forge into the server");
	let merged = Unfinished::new(request.instance_dir.join("server.jar.part"));
	let (vanilla_path, merged_path) = (vanilla_jar.path().to_owned(), merged.path().to_owned());
	tokio::task::spawn_blocking(move || merge(&vanilla_path, &forge_zip, &merged_path)).await.map_err(upstream)??;
	merged.commit(&request.instance_dir.join(SERVER_JAR)).await?;
	Ok(LaunchSpec::jar(SERVER_JAR))
}

async fn cached_library(cache_dir: &Path, library: &Library, stage: Stage<'_>) -> Result<PathBuf> {
	let cached = cache_dir.join("fmllibs").join(library.name);
	if is_file(&cached).await {
		return Ok(cached);
	}
	let checksum = Checksum::new(Algorithm::Sha1, library.sha1)?;
	let label = format!("Downloading {}", library.name);
	let mirror = format!("{FML_MIRROR}/{}", library.name);
	let mut failure = None;
	for url in library.central.map(|path| format!("{MAVEN_CENTRAL}/{path}")).into_iter().chain([mirror]) {
		match download_verified(&url, &cached, Some(&checksum), stage, &label).await {
			Ok(()) => return Ok(cached),
			Err(error) => failure = Some(error),
		}
	}
	Err(failure.unwrap_or_else(|| CommonError::Other(format!("{} has no source", library.name))))
}

/// Mojang's jar with Forge's files laid over it. Forge's `META-INF` holds signatures for a jar of its own, which would
/// make Java refuse the merged one, and Mojang's holds the main class.
fn merge(vanilla: &Path, forge: &Path, merged: &Path) -> Result<()> {
	let mut forge = ZipArchive::new(BufReader::new(File::open(forge)?)).map_err(upstream)?;
	let mut vanilla = ZipArchive::new(BufReader::new(File::open(vanilla)?)).map_err(upstream)?;
	let mut writer = ZipWriter::new(BufWriter::new(File::create(merged)?));
	for index in 0..forge.len() {
		let entry = forge.by_index_raw(index).map_err(upstream)?;
		if !entry.name_raw().starts_with(SIGNATURES) && !entry.is_dir() {
			writer.raw_copy_file(entry).map_err(upstream)?;
		}
	}
	for index in 0..vanilla.len() {
		let entry = vanilla.by_index_raw(index).map_err(upstream)?;
		let name = entry.name_raw();
		let replaced = !name.starts_with(SIGNATURES) && forge.index_for_name_raw(name).is_some();
		if !replaced && !entry.is_dir() {
			writer.raw_copy_file(entry).map_err(upstream)?;
		}
	}
	writer.finish().map_err(upstream)?;
	Ok(())
}

#[cfg(test)]
mod tests {
	use std::io::{Read, Write};

	use zip::write::SimpleFileOptions;

	use super::*;

	fn archive(path: &Path, files: &[(&str, &str)]) {
		let mut writer = ZipWriter::new(File::create(path).expect("create"));
		for (name, content) in files {
			writer.start_file(*name, SimpleFileOptions::default()).expect("start");
			writer.write_all(content.as_bytes()).expect("write");
		}
		writer.finish().expect("finish");
	}

	fn read(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
		let mut text = String::new();
		archive.by_name(name).ok()?.read_to_string(&mut text).ok()?;
		Some(text)
	}

	#[test]
	fn forge_replaces_mojangs_classes_and_keeps_the_main_class() {
		let dir = tempfile::tempdir().expect("tempdir");
		let (vanilla, forge, merged) = (dir.path().join("vanilla.jar"), dir.path().join("forge.zip"), dir.path().join("server.jar"));
		archive(&vanilla, &[("META-INF/MANIFEST.MF", "Main-Class: net.minecraft.server.MinecraftServer"), ("a.class", "mojang"), ("b.class", "mojang")]);
		archive(&forge, &[("META-INF/MANIFEST.MF", "signatures"), ("META-INF/FORGE.SF", "signature"), ("a.class", "forge"), ("cpw/mods/fml/Loader.class", "fml")]);

		merge(&vanilla, &forge, &merged).expect("merge");

		let mut jar = ZipArchive::new(File::open(&merged).expect("open")).expect("zip");
		assert_eq!(jar.len(), 4);
		assert_eq!(read(&mut jar, "META-INF/MANIFEST.MF").as_deref(), Some("Main-Class: net.minecraft.server.MinecraftServer"));
		assert_eq!(read(&mut jar, "a.class").as_deref(), Some("forge"));
		assert_eq!(read(&mut jar, "b.class").as_deref(), Some("mojang"));
		assert_eq!(read(&mut jar, "cpw/mods/fml/Loader.class").as_deref(), Some("fml"));
		assert_eq!(read(&mut jar, "META-INF/FORGE.SF"), None);
	}

	#[test]
	fn each_line_gets_the_libraries_its_fml_checks_for() {
		let names = |mc: &str| libraries(mc).iter().map(|library| library.name).collect::<Vec<_>>();
		assert!(names("1.2.5").is_empty());
		assert_eq!(names("1.3.2"), ["argo-2.25.jar", "guava-12.0.1.jar", "asm-all-4.0.jar"]);
		assert_eq!(names("1.4.7"), ["argo-2.25.jar", "guava-12.0.1.jar", "asm-all-4.0.jar", "bcprov-jdk15on-147.jar"]);
		assert!(names("1.5").contains(&"deobfuscation_data_1.5.zip"));
		assert!(names("1.5.1").contains(&"deobfuscation_data_1.5.1.zip"));
		assert!(names("1.5.2").contains(&"deobfuscation_data_1.5.2.zip"));
	}

	#[test]
	fn old_fml_gets_the_java_8_fix() {
		assert!(needs_java_fixer("1.6.4", "1.6.4-9.11.1.1345"));
		assert!(needs_java_fixer("1.7.2", "1.7.2-10.12.2.1161-mc172"));
		assert!(needs_java_fixer("1.7.10", "1.7.10-10.13.0.1150"));
		assert!(!needs_java_fixer("1.7.10", "1.7.10-10.13.1.1217"));
		assert!(!needs_java_fixer("1.7.10", "1.7.10-10.13.4.1614-1.7.10"));
		assert!(!needs_java_fixer("1.8.9", "1.8.9-11.15.1.2318-1.8.9"));
		assert!(!needs_java_fixer("1.20.1", "1.20.1-47.4.32"));
	}

	#[test]
	fn only_versions_before_the_installer_are_merged() {
		assert!(applies("1.2.5") && applies("1.5.2"));
		assert!(!applies("1.6.1") && !applies("1.7.10") && !applies("1.21.1") && !applies("26.4.1"));
		assert_eq!((classifier("1.2.5"), classifier("1.3.2"), classifier("1.5.2")), ("server", "universal", "universal"));
	}
}
