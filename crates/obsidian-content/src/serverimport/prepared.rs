use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, UserId};
use serde::{Deserialize, Serialize};

use super::ScriptReport;

const FOLDER: &str = "serverpacks";
const ARCHIVE: &str = "server.zip";
const META: &str = "meta.json";
const TTL_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedServer {
	pub owner_id: UserId,
	pub platform: u8,
	pub project_id: String,
	pub version_id: String,
	pub name: String,
	pub mc_version: Option<String>,
	pub loader: Option<String>,
	pub bootstrap: bool,
	pub report: Option<ScriptReport>,
	pub prepared_at: i64,
}

pub(crate) fn new_id() -> String {
	format!("{:032x}", rand::random::<u128>())
}

pub(crate) fn now() -> i64 {
	chrono::Utc::now().timestamp()
}

pub(crate) async fn save_prepared(cache: &Path, id: &str, server: &PreparedServer, archive: &[u8]) -> Result<()> {
	let dir = folder(cache, id)?;
	tokio::fs::create_dir_all(&dir).await?;
	tokio::fs::write(dir.join(ARCHIVE), archive).await?;
	tokio::fs::write(dir.join(META), serde_json::to_vec(server)?).await?;
	Ok(())
}

pub(crate) async fn load_prepared(cache: &Path, id: &str, owner: UserId) -> Result<(PreparedServer, PathBuf)> {
	let dir = folder(cache, id)?;
	let meta = tokio::fs::read(dir.join(META))
		.await
		.map_err(|_| CommonError::NotFound(format!("prepared server {id}")))?;
	let server: PreparedServer = serde_json::from_slice(&meta)?;
	if server.owner_id != owner || server.prepared_at + TTL_SECS < now() {
		return Err(CommonError::NotFound(format!("prepared server {id}")));
	}
	Ok((server, dir.join(ARCHIVE)))
}

pub(crate) fn archive_path(cache: &Path, id: &str) -> Result<PathBuf> {
	Ok(folder(cache, id)?.join(ARCHIVE))
}

fn folder(cache: &Path, id: &str) -> Result<PathBuf> {
	if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
		return Err(CommonError::NotFound(format!("prepared server {id}")));
	}
	Ok(cache.join(FOLDER).join(id))
}
