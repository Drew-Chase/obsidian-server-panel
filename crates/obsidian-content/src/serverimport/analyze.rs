use std::io::{Read, Seek};

use obsidian_common::{Loader, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use zip::ZipArchive;

use super::report::{ScriptReport, is_bootstrapper, zip_report};
use crate::archive;
use crate::modpack::loader_named;

const JSON_LIMIT: u64 = 4 << 20;
const JAR_LIMIT: u64 = 64 << 20;
/// Forge named its server jar `minecraftforge-universal-…` until Minecraft 1.7.
const FORGE_JARS: &[&str] = &["forge-", "minecraftforge-universal-"];
/// Mojang's own name for the server jar that old Forge installs keep beside theirs.
const VANILLA_JAR: &str = "minecraft_server.";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LaunchCandidate {
	pub label: String,
	pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportAnalysis {
	pub draft_id: String,
	pub name: Option<String>,
	pub mc_version: Option<String>,
	pub loader: Option<String>,
	pub loader_version: Option<String>,
	pub launch_candidates: Vec<LaunchCandidate>,
	pub bootstrap: bool,
	pub report: Option<ScriptReport>,
	pub missing: Vec<String>,
}

#[derive(Default)]
struct Found {
	name: Option<String>,
	mc_version: Option<String>,
	loader: Option<Loader>,
	loader_version: Option<String>,
}

impl Found {
	fn set_loader(&mut self, loader: Loader, version: Option<String>) {
		if self.loader.is_none() {
			self.loader = Some(loader);
			self.loader_version = version.filter(|version| !version.is_empty());
		}
	}

	fn set_mc(&mut self, version: Option<String>) {
		if self.mc_version.is_none() {
			self.mc_version = version.filter(|version| !version.is_empty());
		}
	}
}

pub fn analyze_zip(source: impl Read + Seek, draft_id: &str) -> Result<ImportAnalysis> {
	let mut zip = archive::open_reader(source)?;
	let root = archive::wrapper(&zip);
	let names: Vec<String> = zip
		.file_names()
		.filter_map(|name| name.ok())
		.filter_map(|name| name.strip_prefix(root.as_str()).filter(|rest| !rest.is_empty()).map(str::to_owned))
		.collect();
	let mut found = Found::default();
	read_manifests(&mut zip, &root, &mut found);
	read_layout(&names, &mut found);
	if found.mc_version.is_none() {
		found.set_mc(server_jar_version(&mut zip, &root, &names));
	}
	if found.loader.is_none() && names.iter().any(|name| name == "server.jar") {
		found.set_loader(Loader::Vanilla, None);
	}
	let launch_candidates = launch_candidates(&names);
	let report = zip_report(&mut zip);
	let bootstrap = is_bootstrapper(&zip, report.as_ref());
	let missing = missing_fields(&found, bootstrap, launch_candidates.is_empty());
	Ok(ImportAnalysis {
		draft_id: draft_id.to_owned(),
		name: found.name,
		mc_version: found.mc_version,
		loader: found.loader.map(|loader| loader.to_string()),
		loader_version: found.loader_version,
		launch_candidates,
		bootstrap,
		report,
		missing,
	})
}

fn read_manifests<R: Read + Seek>(zip: &mut ZipArchive<R>, root: &str, found: &mut Found) {
	if let Some(value) = json(zip, &format!("{root}manifest.json")) {
		read_curseforge(&value, found);
	}
	if let Some(value) = json(zip, &format!("{root}modrinth.index.json")) {
		read_modrinth(&value, found);
	}
	if let Some(value) = json(zip, &format!("{root}mmc-pack.json")) {
		read_mmc(&value, found);
	}
	if found.name.is_none() {
		found.name = Some(root.trim_end_matches('/').to_owned()).filter(|name| !name.is_empty());
	}
}

fn read_curseforge(value: &Value, found: &mut Found) {
	found.name = found.name.take().or_else(|| text(value, "/name"));
	found.set_mc(text(value, "/minecraft/version"));
	let loaders: Vec<&Value> = value
		.pointer("/minecraft/modLoaders")
		.and_then(Value::as_array)
		.map(|list| list.iter().collect())
		.unwrap_or_default();
	let primary = loaders
		.iter()
		.find(|loader| loader.get("primary").and_then(Value::as_bool) == Some(true))
		.or(loaders.first());
	if let Some(id) = primary.and_then(|loader| loader.get("id")).and_then(Value::as_str) {
		let (name, version) = id.split_once('-').unwrap_or((id, ""));
		if let Some(loader) = loader_named(name) {
			found.set_loader(loader, Some(version.to_owned()));
		}
	}
}

fn read_modrinth(value: &Value, found: &mut Found) {
	found.name = found.name.take().or_else(|| text(value, "/name"));
	found.set_mc(text(value, "/dependencies/minecraft"));
	let loaders = [
		("neoforge", Loader::NeoForge),
		("forge", Loader::Forge),
		("fabric-loader", Loader::Fabric),
		("quilt-loader", Loader::Quilt),
	];
	for (key, loader) in loaders {
		if let Some(version) = text(value, &format!("/dependencies/{key}")) {
			found.set_loader(loader, Some(version));
		}
	}
}

fn read_mmc(value: &Value, found: &mut Found) {
	let components = value.get("components").and_then(Value::as_array).cloned().unwrap_or_default();
	for component in components {
		let uid = component.get("uid").and_then(Value::as_str).unwrap_or_default();
		let version = component.get("version").and_then(Value::as_str).map(str::to_owned);
		match uid {
			"net.minecraft" => found.set_mc(version),
			"net.neoforged" => found.set_loader(Loader::NeoForge, version),
			"net.minecraftforge" => found.set_loader(Loader::Forge, version),
			"net.fabricmc.fabric-loader" => found.set_loader(Loader::Fabric, version),
			"org.quiltmc.quilt-loader" => found.set_loader(Loader::Quilt, version),
			_ => {}
		}
	}
}

fn read_layout(names: &[String], found: &mut Found) {
	for name in names {
		let parts: Vec<&str> = name.split('/').collect();
		match parts.as_slice() {
			["libraries", "net", "neoforged", "neoforge", version, ..] => {
				found.set_loader(Loader::NeoForge, Some((*version).to_owned()));
			}
			["libraries", "net", "minecraftforge", "forge", build, ..] => {
				let (mc, version) = build.split_once('-').unwrap_or(("", build));
				found.set_mc(Some(mc.to_owned()));
				found.set_loader(Loader::Forge, Some(version.to_owned()));
			}
			["libraries", "net", "fabricmc", "fabric-loader", version, ..] => {
				found.set_loader(Loader::Fabric, Some((*version).to_owned()));
			}
			["libraries", "net", "quiltmc", "quilt-loader", version, ..] => {
				found.set_loader(Loader::Quilt, Some((*version).to_owned()));
			}
			["libraries", "net", "minecraft", "server", mc, ..] => found.set_mc(Some((*mc).to_owned())),
			[file] => read_root_file(file, found),
			_ => {}
		}
	}
}

fn read_root_file(file: &str, found: &mut Found) {
	if file == "fabric-server-launch.jar" {
		found.set_loader(Loader::Fabric, None);
	} else if file == "quilt-server-launch.jar" {
		found.set_loader(Loader::Quilt, None);
	} else if file.starts_with("neoforge-") && file.ends_with(".jar") {
		found.set_loader(Loader::NeoForge, None);
	} else if FORGE_JARS.iter().any(|prefix| file.starts_with(prefix)) && file.ends_with(".jar") {
		let versions = forge_jar_versions(file);
		found.set_mc(versions.as_ref().map(|(mc, _)| mc.clone()));
		found.set_loader(Loader::Forge, versions.map(|(_, build)| build));
	} else if let Some(mc) = file.strip_prefix(VANILLA_JAR).and_then(|rest| rest.strip_suffix(".jar")) {
		found.set_mc(Some(mc.to_owned()).filter(|mc| is_version(mc)));
	} else if file.starts_with("paper-") && file.ends_with(".jar") {
		found.set_loader(Loader::Paper, None);
	} else if file.starts_with("purpur-") && file.ends_with(".jar") {
		found.set_loader(Loader::Purpur, None);
	} else if file.starts_with("folia-") && file.ends_with(".jar") {
		found.set_loader(Loader::Folia, None);
	} else if file.starts_with("spigot-") && file.ends_with(".jar") {
		found.set_loader(Loader::Spigot, None);
	}
}

/// `forge-1.12.2-14.23.5.2860.jar`, `forge-1.7.10-10.13.4.1614-1.7.10-universal.jar` and
/// `minecraftforge-universal-1.6.4-9.11.1.1345.jar` all name the Minecraft version, then the build.
fn forge_jar_versions(file: &str) -> Option<(String, String)> {
	let stem = file.strip_suffix(".jar")?;
	let rest = FORGE_JARS.iter().find_map(|prefix| stem.strip_prefix(prefix))?;
	let mut parts = rest.split('-').filter(|part| is_version(part));
	Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
}

fn is_version(text: &str) -> bool {
	text.contains('.') && text.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn server_jar_version<R: Read + Seek>(zip: &mut ZipArchive<R>, root: &str, names: &[String]) -> Option<String> {
	if !names.iter().any(|name| name == "server.jar") {
		return None;
	}
	let jar = archive::read(zip, &format!("{root}server.jar"), JAR_LIMIT)?;
	let mut nested = archive::open(&jar).ok()?;
	let version: Value = serde_json::from_str(&archive::read_text(&mut nested, "version.json")?).ok()?;
	version.get("id").and_then(Value::as_str).map(str::to_owned)
}

fn launch_candidates(names: &[String]) -> Vec<LaunchCandidate> {
	let args_name = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
	let arguments = names
		.iter()
		.filter(|name| name.starts_with("libraries/") && name.ends_with(args_name))
		.map(|name| LaunchCandidate {
			label: name.clone(),
			args: vec![format!("@{name}")],
		});
	let jars = names.iter().filter(|name| is_root_jar(name)).map(|name| LaunchCandidate {
		label: name.clone(),
		args: vec!["-jar".to_owned(), name.clone()],
	});
	arguments.chain(jars).collect()
}

fn is_root_jar(name: &str) -> bool {
	!name.contains('/')
		&& name.ends_with(".jar")
		&& (name == "server.jar"
			|| name == "fabric-server-launch.jar"
			|| name == "quilt-server-launch.jar"
			|| ["neoforge-", "paper-", "purpur-", "folia-", "spigot-"].iter().chain(FORGE_JARS).any(|prefix| name.starts_with(prefix)))
}

fn missing_fields(found: &Found, bootstrap: bool, no_launch: bool) -> Vec<String> {
	let mut missing = Vec::new();
	if found.mc_version.is_none() {
		missing.push("mc_version".to_owned());
	}
	if found.loader.is_none() {
		missing.push("loader".to_owned());
	}
	if !bootstrap && no_launch {
		missing.push("launch".to_owned());
	}
	missing
}

fn json<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<Value> {
	serde_json::from_slice(&archive::read(zip, name, JSON_LIMIT)?).ok()
}

fn text(value: &Value, pointer: &str) -> Option<String> {
	value
		.pointer(pointer)
		.and_then(Value::as_str)
		.filter(|text| !text.is_empty())
		.map(str::to_owned)
}
