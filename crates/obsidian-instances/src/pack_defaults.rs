//! The Default Server Properties mod, which FTB packs ship, replaces `server.properties` with the pack's
//! `default-server.properties` on the first start. That drops the port and RCON settings written for that start, so
//! the panel applies the defaults itself and leaves the mod's own marker, which makes the mod stand down.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;

use obsidian_common::Result;

use crate::properties;

const DEFAULTS: &str = "default-server.properties";
const MARKER: [&str; 2] = ["local", "default-used.marker"];

/// Fills `properties` with the pack's defaults for every key it does not set yet. False when the pack has none, or
/// they were applied before.
pub(crate) async fn adopt(dir: &Path, properties: &mut BTreeMap<String, String>) -> Result<bool> {
	if tokio::fs::try_exists(dir.join(MARKER[0]).join(MARKER[1])).await? {
		return Ok(false);
	}
	let bytes = match tokio::fs::read(dir.join(DEFAULTS)).await {
		Ok(bytes) => bytes,
		Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
		Err(error) => return Err(error.into()),
	};
	for (key, value) in properties::parse(&bytes)? {
		properties.entry(key).or_insert(value);
	}
	Ok(true)
}

pub(crate) async fn mark_adopted(dir: &Path) -> Result<()> {
	let folder = dir.join(MARKER[0]);
	tokio::fs::create_dir_all(&folder).await?;
	tokio::fs::write(folder.join(MARKER[1]), b"").await?;
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn defaults_fill_the_gaps_once_and_never_replace_a_value() {
		let dir = tempfile::tempdir().unwrap();
		tokio::fs::write(dir.path().join(DEFAULTS), "allow-flight=true\nserver-port=25565\n").await.unwrap();
		let mut properties = BTreeMap::from([("server-port".to_owned(), "25570".to_owned())]);

		assert!(adopt(dir.path(), &mut properties).await.unwrap());
		assert_eq!(properties["allow-flight"], "true");
		assert_eq!(properties["server-port"], "25570");

		mark_adopted(dir.path()).await.unwrap();
		assert!(dir.path().join("local/default-used.marker").is_file());
		let mut later = BTreeMap::new();
		assert!(!adopt(dir.path(), &mut later).await.unwrap());
		assert!(later.is_empty());
	}

	#[tokio::test]
	async fn a_server_without_pack_defaults_is_left_alone() {
		let dir = tempfile::tempdir().unwrap();
		let mut properties = BTreeMap::new();
		assert!(!adopt(dir.path(), &mut properties).await.unwrap());
		assert!(!dir.path().join("local").exists());
	}
}
