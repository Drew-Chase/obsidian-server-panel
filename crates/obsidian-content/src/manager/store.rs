use std::collections::HashMap;

use obsidian_common::{CommonError, Loader, Result};
use sqlx::{SqliteExecutor, SqlitePool};

use crate::metadata::{Dependency, METADATA_VERSION, Metadata};
use crate::model::{InstalledContent, PreviousVersion, StagedChange};
use crate::platform::{Kind, Platform};

pub const DISABLED_SUFFIX: &str = ".disabled";

macro_rules! select_rows {
	($filter:literal) => {
		concat!(
			"SELECT id, filename, name, project_id, version_id, platform, kind, instance_id, pinned, previous_filename, previous_version_id, staged_filename, staged_version_id, staged_revert FROM mods ",
			$filter
		)
	};
}

#[derive(sqlx::FromRow)]
struct ModRow {
	id: i64,
	filename: String,
	name: Option<String>,
	project_id: Option<String>,
	version_id: Option<String>,
	platform: Option<i64>,
	kind: i64,
	instance_id: i64,
	pinned: bool,
	previous_filename: Option<String>,
	previous_version_id: Option<String>,
	staged_filename: Option<String>,
	staged_version_id: Option<String>,
	staged_revert: bool,
}

impl From<ModRow> for InstalledContent {
	fn from(row: ModRow) -> Self {
		let previous = row.previous_filename.map(|filename| PreviousVersion {
			filename,
			version_id: row.previous_version_id,
		});
		let staged = if row.staged_revert {
			previous.as_ref().map(|previous| StagedChange {
				filename: previous.filename.clone(),
				version_id: previous.version_id.clone(),
				revert: true,
			})
		} else {
			row.staged_filename.map(|filename| StagedChange {
				filename,
				version_id: row.staged_version_id,
				revert: false,
			})
		};
		Self {
			enabled: !row.filename.ends_with(DISABLED_SUFFIX),
			id: row.id,
			filename: row.filename,
			name: row.name.filter(|value| !value.is_empty()),
			project_id: row.project_id,
			version_id: row.version_id,
			platform: row.platform.and_then(Platform::from_id),
			kind: Kind::from_db(row.kind),
			instance_id: row.instance_id,
			pinned: row.pinned,
			staged,
			previous,
		}
	}
}

pub struct NewRecord<'a> {
	pub instance_id: i64,
	pub filename: &'a str,
	pub project_id: Option<&'a str>,
	pub version_id: Option<&'a str>,
	pub platform: Option<Platform>,
	pub kind: Kind,
	pub icon: Option<Vec<u8>>,
}

pub async fn instance(pool: &SqlitePool, instance_id: i64) -> Result<(Loader, String)> {
	let (loader, mc_version): (String, String) =
		sqlx::query_as("SELECT loader, mc_version FROM instances WHERE id = ?")
			.bind(instance_id)
			.fetch_optional(pool)
			.await?
			.ok_or_else(|| CommonError::NotFound("instance".into()))?;
	let loader = loader
		.parse()
		.map_err(|_| CommonError::Other(format!("unknown loader '{loader}'")))?;
	Ok((loader, mc_version))
}

/// Content installs to Java Edition servers only: Bedrock Dedicated Server has no mods, plugins or packs from these platforms.
pub async fn java_instance(pool: &SqlitePool, instance_id: i64) -> Result<(Loader, String)> {
	let (loader, mc_version) = instance(pool, instance_id).await?;
	if loader.is_bedrock() {
		return Err(CommonError::Invalid("Bedrock servers take no mods, plugins or packs from these platforms".into()));
	}
	Ok((loader, mc_version))
}

pub async fn list(pool: &SqlitePool, instance_id: i64) -> Result<Vec<InstalledContent>> {
	let rows: Vec<ModRow> = sqlx::query_as(select_rows!("WHERE instance_id = ? ORDER BY filename"))
		.bind(instance_id)
		.fetch_all(pool)
		.await?;
	Ok(rows.into_iter().map(InstalledContent::from).collect())
}

pub async fn list_staged(pool: &SqlitePool, instance_id: i64) -> Result<Vec<InstalledContent>> {
	let rows: Vec<ModRow> =
		sqlx::query_as(select_rows!("WHERE instance_id = ? AND (staged_filename IS NOT NULL OR staged_revert = 1) ORDER BY filename"))
			.bind(instance_id)
			.fetch_all(pool)
			.await?;
	Ok(rows.into_iter().map(InstalledContent::from).collect())
}

pub async fn by_id(pool: &SqlitePool, instance_id: i64, mod_id: i64) -> Result<Option<InstalledContent>> {
	let row: Option<ModRow> = sqlx::query_as(select_rows!("WHERE instance_id = ? AND id = ?"))
	.bind(instance_id)
	.bind(mod_id)
	.fetch_optional(pool)
	.await?;
	Ok(row.map(InstalledContent::from))
}

pub async fn by_filename(pool: &SqlitePool, instance_id: i64, filename: &str) -> Result<Option<InstalledContent>> {
	let row: Option<ModRow> = sqlx::query_as(select_rows!("WHERE instance_id = ? AND filename = ?"))
		.bind(instance_id)
		.bind(filename)
		.fetch_optional(pool)
		.await?;
	Ok(row.map(InstalledContent::from))
}

pub async fn icon(pool: &SqlitePool, instance_id: i64, mod_id: i64) -> Result<Option<Vec<u8>>> {
	let row: Option<Option<Vec<u8>>> = sqlx::query_scalar("SELECT icon FROM mods WHERE instance_id = ? AND id = ?")
		.bind(instance_id)
		.bind(mod_id)
		.fetch_optional(pool)
		.await?;
	row.ok_or_else(|| CommonError::NotFound("content".into()))
}

pub async fn insert(pool: &SqlitePool, record: &NewRecord<'_>) -> Result<i64> {
	let result = sqlx::query(
		"INSERT INTO mods (filename, project_id, version_id, icon, platform, kind, instance_id) VALUES (?, ?, ?, ?, ?, ?, ?)",
	)
	.bind(record.filename)
	.bind(record.project_id)
	.bind(record.version_id)
	.bind(record.icon.as_deref())
	.bind(record.platform.map(|platform| platform as i64))
	.bind(record.kind.db_value())
	.bind(record.instance_id)
	.execute(pool)
	.await
	.map_err(|error| unique_conflict(error, record.filename))?;
	Ok(result.last_insert_rowid())
}

pub async fn insert_untracked<'c>(
	executor: impl SqliteExecutor<'c>,
	instance_id: i64,
	filename: &str,
	kind: Kind,
	icon: Option<&[u8]>,
	metadata: &Metadata,
) -> Result<()> {
	sqlx::query(
		"INSERT INTO mods (filename, name, icon, kind, instance_id, mod_id, depends, metadata_version, minecraft_range) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (instance_id, filename) DO NOTHING",
	)
	.bind(filename)
	.bind(metadata.name.as_deref())
	.bind(icon)
	.bind(kind.db_value())
	.bind(instance_id)
	.bind(metadata.mod_id.as_deref())
	.bind(depends_json(&metadata.depends))
	.bind(METADATA_VERSION)
	.bind(metadata.minecraft_range.as_deref())
	.execute(executor)
	.await?;
	Ok(())
}

pub async fn set_association(
	pool: &SqlitePool,
	mod_id: i64,
	platform: Platform,
	project_id: &str,
	version_id: &str,
) -> Result<()> {
	sqlx::query("UPDATE mods SET platform = ?, project_id = ?, version_id = ? WHERE id = ?")
		.bind(platform as i64)
		.bind(project_id)
		.bind(version_id)
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub async fn set_metadata(pool: &SqlitePool, mod_id: i64, metadata: &Metadata) -> Result<()> {
	sqlx::query("UPDATE mods SET name = ?, mod_id = ?, depends = ?, metadata_version = ?, minecraft_range = ? WHERE id = ?")
		.bind(metadata.name.as_deref())
		.bind(metadata.mod_id.as_deref())
		.bind(depends_json(&metadata.depends))
		.bind(METADATA_VERSION)
		.bind(metadata.minecraft_range.as_deref())
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub async fn minecraft_ranges(pool: &SqlitePool, instance_id: i64) -> Result<HashMap<i64, String>> {
	let rows: Vec<(i64, Option<String>)> = sqlx::query_as("SELECT id, minecraft_range FROM mods WHERE instance_id = ?")
		.bind(instance_id)
		.fetch_all(pool)
		.await?;
	Ok(rows
		.into_iter()
		.filter_map(|(id, range)| Some((id, range?)))
		.collect())
}

pub async fn needing_metadata(pool: &SqlitePool, instance_id: i64) -> Result<Vec<InstalledContent>> {
	let rows: Vec<ModRow> = sqlx::query_as(select_rows!("WHERE instance_id = ? AND metadata_version < ?"))
	.bind(instance_id)
	.bind(METADATA_VERSION)
	.fetch_all(pool)
	.await?;
	Ok(rows.into_iter().map(InstalledContent::from).collect())
}

pub async fn metadata_index(pool: &SqlitePool, instance_id: i64) -> Result<Vec<(i64, Option<String>, Vec<Dependency>)>> {
	let rows: Vec<(i64, Option<String>, String)> = sqlx::query_as("SELECT id, mod_id, depends FROM mods WHERE instance_id = ?")
		.bind(instance_id)
		.fetch_all(pool)
		.await?;
	Ok(rows
		.into_iter()
		.map(|(id, mod_id, depends)| (id, mod_id, serde_json::from_str(&depends).unwrap_or_default()))
		.collect())
}

fn depends_json(depends: &[Dependency]) -> String {
	serde_json::to_string(depends).unwrap_or_else(|_| "[]".to_owned())
}

pub async fn delete<'c>(executor: impl SqliteExecutor<'c>, mod_id: i64) -> Result<()> {
	sqlx::query("DELETE FROM mods WHERE id = ?")
		.bind(mod_id)
		.execute(executor)
		.await?;
	Ok(())
}

pub async fn rename(pool: &SqlitePool, mod_id: i64, filename: &str) -> Result<()> {
	sqlx::query("UPDATE mods SET filename = ? WHERE id = ?")
		.bind(filename)
		.bind(mod_id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(crate) fn unique_conflict(error: sqlx::Error, filename: &str) -> CommonError {
	if error
		.as_database_error()
		.is_some_and(|database| database.is_unique_violation())
	{
		CommonError::Conflict(format!("'{filename}' is already installed"))
	} else {
		error.into()
	}
}
