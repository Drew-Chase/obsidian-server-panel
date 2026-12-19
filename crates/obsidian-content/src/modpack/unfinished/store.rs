use obsidian_common::{CommonError, Result};
use sqlx::SqlitePool;

use super::{Progress, Tracked};
use crate::platform::Platform;

const RESTARTED: &str = "the panel stopped while this install was running";

#[derive(sqlx::FromRow)]
pub(super) struct Row {
	pub instance_id: i64,
	pub instance_name: String,
	pub instance_owner: i64,
	pub owner_id: i64,
	pub platform: i64,
	pub project_id: String,
	pub version_id: String,
	pub running: bool,
	pub error: Option<String>,
	pub progress: String,
	pub updated_at: i64,
}

macro_rules! select {
	($tail:literal) => {
		concat!("SELECT m.instance_id, i.name AS instance_name, i.owner_id AS instance_owner, m.owner_id, m.platform, m.project_id, m.version_id, m.running, m.error, m.progress, m.updated_at FROM modpack_installs m JOIN instances i ON i.id = m.instance_id", " ", $tail)
	};
}

impl Row {
	pub fn tracked(&self) -> Result<Tracked> {
		Ok(Tracked {
			instance_id: self.instance_id,
			owner: self.owner_id,
			platform: Platform::from_id(self.platform)
				.ok_or_else(|| CommonError::Other(format!("unknown platform {}", self.platform)))?,
			project_id: self.project_id.clone(),
			version_id: self.version_id.clone(),
			progress: serde_json::from_str(&self.progress)?,
		})
	}
}

pub(super) async fn insert(pool: &SqlitePool, tracked: &Tracked) -> Result<()> {
	sqlx::query(
		"INSERT INTO modpack_installs (instance_id, owner_id, platform, project_id, version_id, progress) VALUES (?, ?, ?, ?, ?, ?)",
	)
	.bind(tracked.instance_id)
	.bind(tracked.owner)
	.bind(tracked.platform as i64)
	.bind(&tracked.project_id)
	.bind(&tracked.version_id)
	.bind(serde_json::to_string(&tracked.progress)?)
	.execute(pool)
	.await?;
	Ok(())
}

pub(super) async fn get(pool: &SqlitePool, instance_id: i64) -> Result<Option<Row>> {
	Ok(sqlx::query_as(select!("WHERE m.instance_id = ?"))
		.bind(instance_id)
		.fetch_optional(pool)
		.await?)
}

pub(super) async fn list(pool: &SqlitePool) -> Result<Vec<Row>> {
	Ok(sqlx::query_as(select!("ORDER BY m.updated_at DESC")).fetch_all(pool).await?)
}

pub(super) async fn save(pool: &SqlitePool, instance_id: i64, progress: &Progress) -> Result<()> {
	sqlx::query("UPDATE modpack_installs SET progress = ?, updated_at = unixepoch() WHERE instance_id = ?")
		.bind(serde_json::to_string(progress)?)
		.bind(instance_id)
		.execute(pool)
		.await?;
	Ok(())
}

/// Marks the install as running, so a second resume, an upload or a removal waits for this one.
pub(super) async fn claim(pool: &SqlitePool, instance_id: i64, clear_error: bool) -> Result<()> {
	let claimed = sqlx::query(
		"UPDATE modpack_installs SET running = 1, error = CASE WHEN ? THEN NULL ELSE error END, updated_at = unixepoch() WHERE instance_id = ? AND running = 0",
	)
	.bind(clear_error)
	.bind(instance_id)
	.execute(pool)
	.await?
	.rows_affected();
	if claimed == 1 {
		return Ok(());
	}
	match get(pool, instance_id).await? {
		Some(_) => Err(running()),
		None => Err(CommonError::NotFound("unfinished modpack install".into())),
	}
}

pub(super) async fn release(pool: &SqlitePool, instance_id: i64) -> Result<()> {
	sqlx::query("UPDATE modpack_installs SET running = 0, updated_at = unixepoch() WHERE instance_id = ?")
		.bind(instance_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(super) async fn stop(pool: &SqlitePool, instance_id: i64, error: &str) -> Result<()> {
	sqlx::query("UPDATE modpack_installs SET running = 0, error = ?, updated_at = unixepoch() WHERE instance_id = ?")
		.bind(error)
		.bind(instance_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(super) async fn remove(pool: &SqlitePool, instance_id: i64) -> Result<()> {
	sqlx::query("DELETE FROM modpack_installs WHERE instance_id = ?")
		.bind(instance_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(super) async fn remove_idle(pool: &SqlitePool, instance_id: i64) -> Result<()> {
	let removed = sqlx::query("DELETE FROM modpack_installs WHERE instance_id = ? AND running = 0")
		.bind(instance_id)
		.execute(pool)
		.await?
		.rows_affected();
	if removed == 1 {
		return Ok(());
	}
	match get(pool, instance_id).await? {
		Some(_) => Err(running()),
		None => Err(CommonError::NotFound("unfinished modpack install".into())),
	}
}

pub(super) async fn is_running(pool: &SqlitePool, instance_id: i64) -> Result<bool> {
	let running: Option<bool> = sqlx::query_scalar("SELECT running FROM modpack_installs WHERE instance_id = ?")
		.bind(instance_id)
		.fetch_optional(pool)
		.await?;
	Ok(running.unwrap_or(false))
}

/// No install task survives a panel restart, so every install still marked running was abandoned.
pub(super) async fn recover(pool: &SqlitePool) -> Result<u64> {
	Ok(sqlx::query("UPDATE modpack_installs SET running = 0, error = COALESCE(error, ?) WHERE running = 1")
		.bind(RESTARTED)
		.execute(pool)
		.await?
		.rows_affected())
}

pub(super) fn running() -> CommonError {
	CommonError::Conflict("this modpack install is running; cancel its task or wait for it to finish".into())
}
