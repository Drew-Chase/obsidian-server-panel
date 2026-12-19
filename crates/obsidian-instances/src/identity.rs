use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use obsidian_common::{CommonError, Result};

use crate::entries::{USERCACHE, matches_player, read_entries, text};
use crate::model::{PlayerLookup, UuidSource};
use crate::mojang::Mojang;
use crate::properties;

const MAX_NAME_LEN: usize = 16;

pub(crate) fn validate_name(name: &str) -> Result<()> {
	let valid = !name.is_empty()
		&& name.len() <= MAX_NAME_LEN
		&& name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
	if valid {
		Ok(())
	} else {
		Err(CommonError::Invalid(format!("'{name}' is not a valid player name")))
	}
}

/// What Java's `UUID.nameUUIDFromBytes("OfflinePlayer:<name>")` gives, which is what a server with
/// `online-mode=false` assigns. It depends on the exact capitalisation the player joins with.
pub(crate) fn offline_uuid(name: &str) -> String {
	let mut hash: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
	hash[6] = (hash[6] & 0x0f) | 0x30;
	hash[8] = (hash[8] & 0x3f) | 0x80;
	let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
	format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

async fn read_optional(path: PathBuf) -> Option<String> {
	tokio::fs::read_to_string(path).await.ok()
}

fn flag(text: Option<&str>, path: &[&str]) -> Option<bool> {
	obsidian_maps::yaml_scalar(text?, path).ok()??.trim().parse().ok()
}

/// A backend behind an online-mode BungeeCord or Velocity proxy runs with `online-mode=false`, yet its players
/// carry their Mojang UUIDs, which the proxy forwards.
async fn behind_online_proxy(dir: &Path) -> bool {
	let spigot = read_optional(dir.join("spigot.yml")).await;
	let global = read_optional(dir.join("config").join("paper-global.yml")).await;
	let legacy = read_optional(dir.join("paper.yml")).await;
	let (global, legacy) = (global.as_deref(), legacy.as_deref());
	let forwarded = |enabled: Option<bool>, online: Option<bool>| enabled == Some(true) && online != Some(false);
	let bungee_online =
		flag(global, &["proxies", "bungee-cord", "online-mode"]).or_else(|| flag(legacy, &["settings", "bungee-online-mode"]));
	forwarded(flag(spigot.as_deref(), &["settings", "bungeecord"]), bungee_online)
		|| forwarded(flag(global, &["proxies", "velocity", "enabled"]), flag(global, &["proxies", "velocity", "online-mode"]))
		|| forwarded(
			flag(legacy, &["settings", "velocity-support", "enabled"]),
			flag(legacy, &["settings", "velocity-support", "online-mode"]),
		)
}

pub(crate) async fn online_uuids(dir: &Path) -> Result<bool> {
	let properties = properties::read(dir).await?;
	let online = properties.get("online-mode").is_none_or(|value| !value.trim().eq_ignore_ascii_case("false"));
	Ok(online || behind_online_proxy(dir).await)
}

async fn cached(dir: &Path, name: &str) -> Result<Option<PlayerLookup>> {
	Ok(read_entries(dir, USERCACHE).await?.iter().find(|entry| matches_player(entry, None, name)).and_then(|entry| {
		Some(PlayerLookup {
			name: text(entry, "name")?.to_owned(),
			uuid: text(entry, "uuid")?.to_owned(),
			source: UuidSource::Usercache,
		})
	}))
}

pub(crate) async fn resolve(dir: &Path, mojang: &Mojang, name: &str) -> Result<PlayerLookup> {
	validate_name(name)?;
	if let Some(known) = cached(dir, name).await? {
		return Ok(known);
	}
	if !online_uuids(dir).await? {
		return Ok(PlayerLookup { name: name.to_owned(), uuid: offline_uuid(name), source: UuidSource::Offline });
	}
	let profile = mojang.lookup(name).await?;
	Ok(PlayerLookup { name: profile.name, uuid: profile.uuid, source: UuidSource::Mojang })
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rejects_unsafe_names() {
		assert!(validate_name("Steve_01").is_ok());
		assert!(validate_name("bad name").is_err());
		assert!(validate_name("x;stop").is_err());
		assert!(validate_name("seventeen_chars_x").is_err());
	}

	#[test]
	fn offline_uuids_match_java() {
		assert_eq!(offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
		assert_ne!(offline_uuid("notch"), offline_uuid("Notch"));
	}

	#[tokio::test]
	async fn offline_servers_derive_the_uuid_without_asking_mojang() {
		let dir = tempfile::tempdir().unwrap();
		std::fs::write(dir.path().join("server.properties"), "online-mode=false\n").unwrap();
		let found = resolve(dir.path(), &Mojang::with_base("http://127.0.0.1:1"), "Notch").await.unwrap();
		assert_eq!(found.source, UuidSource::Offline);
		assert_eq!(found.uuid, offline_uuid("Notch"));
	}

	#[tokio::test]
	async fn the_usercache_wins_and_fixes_the_capitalisation() {
		let dir = tempfile::tempdir().unwrap();
		std::fs::write(
			dir.path().join("usercache.json"),
			r#"[{"name":"Notch","uuid":"069a79f4-44e9-4726-a5be-fca90e38aaf5","expiresOn":"2030-01-01 00:00:00 +0000"}]"#,
		)
		.unwrap();
		let found = resolve(dir.path(), &Mojang::with_base("http://127.0.0.1:1"), "notch").await.unwrap();
		assert_eq!(found.source, UuidSource::Usercache);
		assert_eq!(found.name, "Notch");
	}

	#[tokio::test]
	async fn online_servers_ask_mojang_for_unknown_players() {
		let dir = tempfile::tempdir().unwrap();
		let error = resolve(dir.path(), &Mojang::with_base("http://127.0.0.1:1"), "Notch").await.unwrap_err();
		assert!(matches!(error, CommonError::Conflict(_)), "{error}");
	}

	#[tokio::test]
	async fn proxied_backends_keep_mojang_uuids() {
		let dir = tempfile::tempdir().unwrap();
		let global = dir.path().join("config").join("paper-global.yml");
		std::fs::write(dir.path().join("server.properties"), "online-mode=false\n").unwrap();
		assert!(!online_uuids(dir.path()).await.unwrap());
		std::fs::create_dir(dir.path().join("config")).unwrap();
		std::fs::write(&global, "proxies:\n  velocity:\n    enabled: true\n    online-mode: true\n").unwrap();
		assert!(online_uuids(dir.path()).await.unwrap());
		std::fs::write(&global, "proxies:\n  velocity:\n    enabled: true\n    online-mode: false\n").unwrap();
		assert!(!online_uuids(dir.path()).await.unwrap());
		std::fs::write(dir.path().join("spigot.yml"), "settings:\n  bungeecord: true\n").unwrap();
		assert!(online_uuids(dir.path()).await.unwrap());
	}
}
