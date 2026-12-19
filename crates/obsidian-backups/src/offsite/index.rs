use std::collections::HashSet;

use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result};
use sqlx::{FromRow, SqlitePool};

use super::model::OffsiteSnapshot;
use crate::model::SnapshotInfo;

#[derive(FromRow)]
struct Row {
	id: String,
	label: String,
	file_count: i64,
	size_bytes: i64,
	created_at: i64,
	uploaded_at: i64,
}

fn timestamp(seconds: i64) -> DateTime<Utc> {
	DateTime::from_timestamp(seconds, 0).unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
}

pub(crate) async fn created_at(pool: &SqlitePool, instance: InstanceId) -> Result<i64> {
	sqlx::query_scalar("SELECT created_at FROM instances WHERE id = ?")
		.bind(instance)
		.fetch_optional(pool)
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("instance {instance}")))
}

pub(crate) async fn list(pool: &SqlitePool, folder: &str, local: &HashSet<String>) -> Result<Vec<OffsiteSnapshot>> {
	let rows = sqlx::query_as::<_, Row>(
		"SELECT id, label, file_count, size_bytes, created_at, uploaded_at FROM offsite_snapshots \
		 WHERE folder = ? ORDER BY created_at DESC, id DESC",
	)
	.bind(folder)
	.fetch_all(pool)
	.await?;
	Ok(rows
		.into_iter()
		.map(|row| OffsiteSnapshot {
			local: local.contains(&row.id),
			id: row.id,
			label: row.label,
			file_count: row.file_count.max(0) as u64,
			size_bytes: row.size_bytes.max(0) as u64,
			created_at: timestamp(row.created_at),
			uploaded_at: timestamp(row.uploaded_at),
		})
		.collect())
}

pub(crate) async fn ids(pool: &SqlitePool, folder: &str) -> Result<HashSet<String>> {
	let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM offsite_snapshots WHERE folder = ?").bind(folder).fetch_all(pool).await?;
	Ok(ids.into_iter().collect())
}

pub(crate) async fn insert(pool: &SqlitePool, instance: InstanceId, folder: &str, info: &SnapshotInfo) -> Result<()> {
	sqlx::query(
		"INSERT INTO offsite_snapshots (folder, id, instance_id, label, file_count, size_bytes, created_at) \
		 VALUES (?, ?, ?, ?, ?, ?, ?) \
		 ON CONFLICT (folder, id) DO UPDATE SET uploaded_at = unixepoch()",
	)
	.bind(folder)
	.bind(info.id.as_str())
	.bind(instance)
	.bind(info.label.as_str())
	.bind(info.file_count as i64)
	.bind(info.size_bytes as i64)
	.bind(info.created_at.timestamp())
	.execute(pool)
	.await?;
	Ok(())
}

pub(crate) async fn remove(pool: &SqlitePool, folder: &str, id: &str) -> Result<()> {
	sqlx::query("DELETE FROM offsite_snapshots WHERE folder = ? AND id = ?").bind(folder).bind(id).execute(pool).await?;
	Ok(())
}

pub(crate) async fn folders_of(pool: &SqlitePool, instance: InstanceId) -> Result<Vec<String>> {
	Ok(sqlx::query_scalar("SELECT DISTINCT folder FROM offsite_snapshots WHERE instance_id = ?").bind(instance).fetch_all(pool).await?)
}

pub(crate) async fn remove_folder(pool: &SqlitePool, folder: &str) -> Result<()> {
	sqlx::query("DELETE FROM offsite_snapshots WHERE folder = ?").bind(folder).execute(pool).await?;
	Ok(())
}
