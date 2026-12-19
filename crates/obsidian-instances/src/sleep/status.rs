//! What a sleeping server shows in the server list. The status reply the server itself last gave is kept on disk, so
//! modded clients still see the version and mod list they expect.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use obsidian_common::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::Instance;
use crate::sleep::protocol;

const SNAPSHOT_DIR: &str = ".obsidian";
const SNAPSHOT_FILE: &str = "sleep.json";
const ICON_FILE: &str = "server-icon.png";
const MAX_ICON_BYTES: u64 = 64 * 1024;
const DEFAULT_MOTD: &str = "A Minecraft Server";
const DEFAULT_MAX_PLAYERS: u32 = 20;
const NOTICE: &str = "Sleeping. Join to wake it up.";

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Snapshot {
	#[serde(default)]
	pub status: Option<Value>,
	#[serde(default)]
	pub startup_secs: Option<u64>,
	#[serde(default)]
	pub software: Option<String>,
}

impl Snapshot {
	pub async fn load(dir: &Path) -> Self {
		match tokio::fs::read(dir.join(SNAPSHOT_DIR).join(SNAPSHOT_FILE)).await {
			Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
			Err(_) => Self::default(),
		}
	}

	/// Keeps a status reply without its player sample, which names whoever was online.
	pub fn from_reply(raw: &[u8], startup_secs: Option<u64>, software: String) -> Option<Self> {
		let mut status: Value = serde_json::from_slice(raw).ok()?;
		let players = status.get_mut("players")?.as_object_mut()?;
		players.remove("sample");
		players.insert("online".into(), json!(0));
		Some(Self { status: Some(status), startup_secs, software: Some(software) })
	}

	pub async fn save(&self, dir: &Path) -> Result<()> {
		let folder = dir.join(SNAPSHOT_DIR);
		tokio::fs::create_dir_all(&folder).await?;
		let staged = folder.join(format!("{SNAPSHOT_FILE}.tmp"));
		tokio::fs::write(&staged, serde_json::to_vec(self)?).await?;
		tokio::fs::rename(&staged, folder.join(SNAPSHOT_FILE)).await?;
		Ok(())
	}
}

pub(crate) struct Presence {
	status: Option<Value>,
	motd: String,
	version: String,
	max_players: u32,
	favicon: Option<String>,
	pub startup_secs: Option<u64>,
}

impl Presence {
	pub async fn load(instance: &Instance, properties: &BTreeMap<String, String>) -> Self {
		let mut snapshot = Snapshot::load(&instance.directory).await;
		if snapshot.software.as_deref() != Some(software(instance).as_str()) {
			snapshot.status = None;
		}
		let cached_icon = snapshot.status.as_ref().is_some_and(|status| status.get("favicon").is_some());
		let favicon = if cached_icon { None } else { icon(&instance.directory).await };
		Self::new(snapshot, properties, instance.mc_version.clone(), favicon)
	}

	fn new(snapshot: Snapshot, properties: &BTreeMap<String, String>, version: String, favicon: Option<String>) -> Self {
		let motd = properties.get("motd").map_or(DEFAULT_MOTD, String::as_str).lines().next().unwrap_or_default().to_owned();
		let max_players = properties.get("max-players").and_then(|value| value.trim().parse().ok()).unwrap_or(DEFAULT_MAX_PLAYERS);
		Self { status: snapshot.status, motd, version, max_players, favicon, startup_secs: snapshot.startup_secs }
	}

	/// The status reply. Without a stored reply the client's own protocol is echoed, so it offers to join.
	pub fn status_json(&self, client_protocol: i32) -> String {
		let mut status = self
			.status
			.clone()
			.filter(Value::is_object)
			.unwrap_or_else(|| json!({ "version": { "name": self.version, "protocol": client_protocol } }));
		status["players"] = json!({ "max": self.max_players, "online": 0 });
		status["description"] = json!({ "text": format!("{}\n", self.motd), "extra": [{ "text": NOTICE, "color": "gray" }] });
		if let Some(favicon) = &self.favicon {
			status["favicon"] = json!(favicon);
		}
		status.to_string()
	}

	pub fn legacy_reply(&self) -> Vec<u8> {
		let version = self.status.as_ref().and_then(|status| status["version"]["name"].as_str()).unwrap_or(&self.version);
		protocol::legacy_status(version, NOTICE, self.max_players)
	}
}

/// A reply from other server software would show the wrong version, so it is only replayed for the software that gave it.
pub(crate) fn software(instance: &Instance) -> String {
	format!("{}:{}:{}", instance.loader, instance.mc_version, instance.loader_version.as_deref().unwrap_or_default())
}

async fn icon(dir: &Path) -> Option<String> {
	let path = dir.join(ICON_FILE);
	let size = tokio::fs::metadata(&path).await.ok()?.len();
	if size > MAX_ICON_BYTES {
		return None;
	}
	let bytes = tokio::fs::read(&path).await.ok()?;
	Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn properties(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
		entries.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
	}

	#[test]
	fn a_stored_reply_keeps_its_version_and_mods_but_not_its_players() {
		let raw = br#"{"version":{"name":"1.20.1","protocol":763},"players":{"max":10,"online":2,"sample":[{"name":"Alex","id":"x"}]},"forgeData":{"fmlNetworkVersion":3}}"#;
		let snapshot = Snapshot::from_reply(raw, Some(42), "fabric:1.20.1:0.16.9".into()).expect("snapshot");
		let presence = Presence::new(snapshot, &properties(&[("motd", "Survival\nsecond line"), ("max-players", "8")]), "1.20.1".into(), None);
		let status: Value = serde_json::from_str(&presence.status_json(769)).unwrap();
		assert_eq!(status["version"]["protocol"], 763);
		assert_eq!(status["forgeData"]["fmlNetworkVersion"], 3);
		assert_eq!(status["players"], json!({ "max": 8, "online": 0 }));
		assert_eq!(status["description"]["text"], "Survival\n");
		assert_eq!(presence.startup_secs, Some(42));
	}

	#[test]
	fn without_a_stored_reply_the_client_protocol_is_echoed() {
		let presence = Presence::new(Snapshot::default(), &BTreeMap::new(), "1.21.4".into(), Some("data:image/png;base64,AA==".into()));
		let status: Value = serde_json::from_str(&presence.status_json(769)).unwrap();
		assert_eq!(status["version"], json!({ "name": "1.21.4", "protocol": 769 }));
		assert_eq!(status["players"]["max"], DEFAULT_MAX_PLAYERS);
		assert_eq!(status["description"]["text"], format!("{DEFAULT_MOTD}\n"));
		assert_eq!(status["favicon"], "data:image/png;base64,AA==");
	}

	#[test]
	fn a_reply_that_is_not_a_status_is_not_kept() {
		assert!(Snapshot::from_reply(b"not json", None, String::new()).is_none());
		assert!(Snapshot::from_reply(br#"{"description":"loading"}"#, None, String::new()).is_none());
	}

	#[tokio::test]
	async fn snapshots_survive_a_save_and_load() {
		let dir = tempfile::tempdir().unwrap();
		let snapshot = Snapshot::from_reply(br#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":20,"online":0}}"#, Some(30), "vanilla:1.21.4:".into()).unwrap();
		snapshot.save(dir.path()).await.unwrap();
		let loaded = Snapshot::load(dir.path()).await;
		assert_eq!(loaded.startup_secs, Some(30));
		assert_eq!(loaded.status, snapshot.status);
		assert_eq!(loaded.software.as_deref(), Some("vanilla:1.21.4:"));
	}
}
