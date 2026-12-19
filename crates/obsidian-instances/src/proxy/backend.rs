//! The game server's side of a link. A linked server must leave authentication to the proxy (`online-mode=false`), so it
//! listens on 127.0.0.1 only: nobody can reach it except through the proxy, which is what keeps offline mode safe.

use std::io::ErrorKind;
use std::path::Path;

use obsidian_common::{CommonError, Loader, Result};
use toml_edit::{Document, value};

use super::forwarding::uses_paper_global;
use super::{Forwarding, yaml};
use crate::model::Instance;
use crate::properties;

pub(crate) const ONLINE_MODE: &str = "online-mode";
pub(crate) const SERVER_IP: &str = "server-ip";
pub(crate) const LOOPBACK: &str = "127.0.0.1";
const SPIGOT: &str = "spigot.yml";
pub(crate) const PAPER_GLOBAL: &str = "config/paper-global.yml";
const PAPER_LEGACY: &str = "paper.yml";
const FABRIC_PROXY: &str = "config/FabricProxy-Lite.toml";
const FABRIC_PROXY_JAR: &str = "fabricproxy-lite";
const MAX_SECRET_LENGTH: usize = 256;

pub(crate) struct Previous {
	pub online_mode: Option<String>,
	pub server_ip: Option<String>,
}

pub(crate) async fn previous(dir: &Path) -> Result<Previous> {
	let stored = properties::read(dir).await?;
	Ok(Previous { online_mode: stored.get(ONLINE_MODE).cloned(), server_ip: stored.get(SERVER_IP).cloned() })
}

/// The proxy owns these keys while the link exists, so a save from the Properties tab cannot reopen the server.
pub(crate) fn pin_properties(properties: &mut std::collections::BTreeMap<String, String>) {
	properties.insert(ONLINE_MODE.into(), "false".into());
	properties.insert(SERVER_IP.into(), LOOPBACK.into());
}

pub(crate) async fn apply(server: &Instance, mode: Forwarding, secret: &str) -> Result<()> {
	let dir = &server.directory;
	let mut stored = properties::read(dir).await?;
	let before = stored.clone();
	pin_properties(&mut stored);
	if stored != before {
		properties::write(dir, &stored).await?;
	}
	if server.loader.is_bukkit() && server.loader != Loader::CraftBukkit {
		let legacy = mode == Forwarding::Legacy;
		edit_file(&dir.join(SPIGOT), legacy, |text| yaml::edit(text, SPIGOT, |config| config.set("settings.bungeecord", legacy)))
			.await?;
	}
	if server.loader.is_paper() {
		set_paper_velocity(server, mode == Forwarding::Modern, secret).await?;
	}
	if mode == Forwarding::Modern && matches!(server.loader, Loader::Fabric | Loader::Quilt) {
		edit_file(&dir.join(FABRIC_PROXY), true, |text| {
			let mut doc: Document =
				text.parse().map_err(|error| CommonError::Invalid(format!("{FABRIC_PROXY} is not valid TOML: {error}")))?;
			doc["hackOnlineMode"] = value(true);
			doc["secret"] = value(secret);
			Ok(doc.to_string())
		})
		.await?;
	}
	Ok(())
}

pub(crate) async fn release(server: &Instance, previous: &Previous) -> Result<()> {
	let dir = &server.directory;
	let mut stored = properties::read(dir).await?;
	let before = stored.clone();
	restore(&mut stored, ONLINE_MODE, previous.online_mode.as_deref().or(Some("true")));
	restore(&mut stored, SERVER_IP, previous.server_ip.as_deref());
	if stored != before {
		properties::write(dir, &stored).await?;
	}
	if server.loader.is_bukkit() {
		edit_file(&dir.join(SPIGOT), false, |text| yaml::edit(text, SPIGOT, |config| config.set("settings.bungeecord", false)))
			.await?;
	}
	if server.loader.is_paper() {
		set_paper_velocity(server, false, "").await?;
	}
	Ok(())
}

fn restore(properties: &mut std::collections::BTreeMap<String, String>, key: &str, value: Option<&str>) {
	match value {
		Some(value) => properties.insert(key.into(), value.into()),
		None => properties.remove(key),
	};
}

async fn set_paper_velocity(server: &Instance, enabled: bool, secret: &str) -> Result<()> {
	let dir = &server.directory;
	let global = dir.join(PAPER_GLOBAL);
	let legacy = dir.join(PAPER_LEGACY);
	let use_global = exists(&global).await || (!exists(&legacy).await && uses_paper_global(&server.mc_version));
	let (path, file, prefix) =
		if use_global { (global, PAPER_GLOBAL, "proxies.velocity") } else { (legacy, PAPER_LEGACY, "settings.velocity-support") };
	edit_file(&path, enabled, |text| {
		yaml::edit(text, file, |config| {
			config.set(&format!("{prefix}.enabled"), enabled)?;
			if enabled {
				config.set(&format!("{prefix}.online-mode"), true)?;
				config.set(&format!("{prefix}.secret"), secret)?;
			}
			Ok(())
		})
	})
	.await
}

pub(crate) async fn has_fabric_proxy(dir: &Path) -> bool {
	let Ok(mut entries) = tokio::fs::read_dir(dir.join("mods")).await else { return false };
	while let Ok(Some(entry)) = entries.next_entry().await {
		let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
		if name.starts_with(FABRIC_PROXY_JAR) && name.ends_with(".jar") {
			return true;
		}
	}
	false
}

/// Reads the proxy's forwarding secret, writing a fresh one when it is missing or not a plain token.
pub(crate) async fn forwarding_secret(path: &Path) -> Result<String> {
	if let Ok(metadata) = tokio::fs::symlink_metadata(path).await
		&& metadata.is_file()
		&& metadata.len() <= MAX_SECRET_LENGTH as u64
		&& let Ok(text) = tokio::fs::read_to_string(path).await
		&& is_token(text.trim())
	{
		return Ok(text.trim().to_owned());
	}
	refuse_link(path).await?;
	let secret = obsidian_auth::generate_token();
	tokio::fs::write(path, &secret).await?;
	Ok(secret)
}

fn is_token(text: &str) -> bool {
	!text.is_empty() && text.len() <= MAX_SECRET_LENGTH && text.bytes().all(|byte| byte.is_ascii_graphic())
}

async fn exists(path: &Path) -> bool {
	tokio::fs::symlink_metadata(path).await.is_ok()
}

async fn refuse_link(path: &Path) -> Result<()> {
	match tokio::fs::symlink_metadata(path).await {
		Ok(metadata) if metadata.file_type().is_symlink() => {
			Err(CommonError::Invalid(format!("{} is a link, so the panel will not write to it", path.display())))
		}
		_ => Ok(()),
	}
}

/// Edits a server's config file. A missing file is created only when `create` is set, so turning a setting off never
/// leaves behind a file the server did not write.
pub(crate) async fn edit_file(path: &Path, create: bool, edit: impl FnOnce(&str) -> Result<String>) -> Result<()> {
	refuse_link(path).await?;
	let text = match tokio::fs::read_to_string(path).await {
		Ok(text) => text,
		Err(error) if error.kind() == ErrorKind::NotFound && create => String::new(),
		Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
		Err(error) => return Err(error.into()),
	};
	let edited = edit(&text)?;
	if edited == text {
		return Ok(());
	}
	if let Some(parent) = path.parent() {
		tokio::fs::create_dir_all(parent).await?;
	}
	tokio::fs::write(path, edited).await?;
	Ok(())
}
