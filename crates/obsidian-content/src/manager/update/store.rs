use obsidian_common::Result;
use sqlx::SqlitePool;

use crate::manager::store::unique_conflict;
use crate::model::ReleaseChannel;

pub(crate) struct Applied<'a> {
	pub filename: &'a str,
	pub version_id: Option<&'a str>,
	pub previous: Option<(&'a str, Option<&'a str>)>,
	pub icon: Option<&'a [u8]>,
}

pub(crate) async fn record_applied(pool: &SqlitePool, mod_id: i64, applied: &Applied<'_>) -> Result<()> {
	let (previous_filename, previous_version_id) = applied.previous.unzip();
	sqlx::query(
		"UPDATE mods SET filename = ?, version_id = ?, icon = COALESCE(?, icon), metadata_version = 0, previous_filename = ?, previous_version_id = ?, staged_filename = NULL, staged_version_id = NULL, staged_revert = 0 WHERE id = ?",
	)
	.bind(applied.filename)
	.bind(applied.version_id)
	.bind(applied.icon)
	.bind(previous_filename)
	.bind(previous_version_id.flatten())
	.bind(mod_id)
	.execute(pool)
	.await
	.map_err(|error| unique_conflict(error, applied.filename))?;
	Ok(())
}

pub(crate) async fn set_staged(pool: &SqlitePool, mod_id: i64, filename: &str, version_id: &str) -> Result<()> {
	sqlx::query("UPDATE mods SET staged_filename = ?, staged_version_id = ?, staged_revert = 0 WHERE id = ?")
		.bind(filename)
		.bind(version_id)
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(crate) async fn set_staged_revert(pool: &SqlitePool, mod_id: i64) -> Result<()> {
	sqlx::query("UPDATE mods SET staged_filename = NULL, staged_version_id = NULL, staged_revert = 1 WHERE id = ?")
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(crate) async fn clear_staged(pool: &SqlitePool, mod_id: i64) -> Result<()> {
	sqlx::query("UPDATE mods SET staged_filename = NULL, staged_version_id = NULL, staged_revert = 0 WHERE id = ?")
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(crate) async fn clear_history(pool: &SqlitePool, mod_id: i64) -> Result<()> {
	sqlx::query(
		"UPDATE mods SET previous_filename = NULL, previous_version_id = NULL, staged_filename = NULL, staged_version_id = NULL, staged_revert = 0 WHERE id = ?",
	)
	.bind(mod_id)
	.execute(pool)
	.await?;
	Ok(())
}

pub(crate) async fn set_pinned(pool: &SqlitePool, mod_id: i64, pinned: bool) -> Result<()> {
	sqlx::query("UPDATE mods SET pinned = ? WHERE id = ?")
		.bind(pinned)
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(crate) async fn channel(pool: &SqlitePool, instance_id: i64) -> Result<ReleaseChannel> {
	let stored: Option<String> = sqlx::query_scalar("SELECT channel FROM instance_content_settings WHERE instance_id = ?")
		.bind(instance_id)
		.fetch_optional(pool)
		.await?;
	Ok(stored.as_deref().map(ReleaseChannel::of).unwrap_or_default())
}

pub(crate) async fn set_channel(pool: &SqlitePool, instance_id: i64, channel: ReleaseChannel) -> Result<()> {
	sqlx::query(
		"INSERT INTO instance_content_settings (instance_id, channel) VALUES (?, ?) ON CONFLICT (instance_id) DO UPDATE SET channel = excluded.channel",
	)
	.bind(instance_id)
	.bind(channel.as_str())
	.execute(pool)
	.await?;
	Ok(())
}
