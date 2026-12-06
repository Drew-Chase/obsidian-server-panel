use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, UserId};
use serde::{Deserialize, Serialize};

use super::prepared::{new_id, now};

const FOLDER: &str = "imports";
const META: &str = "draft.json";
const ARCHIVE: &str = "server.zip";
const TTL_SECS: i64 = 24 * 60 * 60;

#[derive(Serialize, Deserialize)]
struct DraftMeta {
	owner_id: UserId,
	created_at: i64,
}

pub async fn create_draft(cache: &Path, owner: UserId) -> Result<String> {
	let id = new_id();
	let dir = folder(cache, &id)?;
	tokio::fs::create_dir_all(&dir).await?;
	let meta = DraftMeta {
		owner_id: owner,
		created_at: now(),
	};
	tokio::fs::write(dir.join(META), serde_json::to_vec(&meta)?).await?;
	Ok(id)
}

pub async fn draft_dir(cache: &Path, id: &str, owner: UserId) -> Result<PathBuf> {
	let dir = folder(cache, id)?;
	let bytes = tokio::fs::read(dir.join(META)).await.map_err(|_| missing(id))?;
	let meta: DraftMeta = serde_json::from_slice(&bytes)?;
	if meta.owner_id != owner || meta.created_at + TTL_SECS < now() {
		return Err(missing(id));
	}
	Ok(dir)
}

pub async fn discard_draft(cache: &Path, id: &str, owner: UserId) -> Result<()> {
	let dir = draft_dir(cache, id, owner).await?;
	tokio::fs::remove_dir_all(dir).await?;
	Ok(())
}

pub fn zip_path(dir: &Path) -> PathBuf {
	dir.join(ARCHIVE)
}

fn folder(cache: &Path, id: &str) -> Result<PathBuf> {
	if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
		return Err(missing(id));
	}
	Ok(cache.join(FOLDER).join(id))
}

fn missing(id: &str) -> CommonError {
	CommonError::NotFound(format!("import {id}"))
}
