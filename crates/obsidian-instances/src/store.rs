use std::path::PathBuf;
use std::str::FromStr;

use chrono::DateTime;
use obsidian_common::{CommonError, InstanceId, Loader, Result};
use sqlx::{FromRow, SqlitePool};

use crate::model::Instance;

macro_rules! instance_select {
	($tail:literal) => {
		concat!(
			"SELECT id, owner_id, name, slug, loader, mc_version, loader_version, java_runtime_id, jvm_args, minecraft_args, ",
			"memory_min, memory_max, port, upnp_enabled, rcon_enabled, rcon_port, auto_start, crash_restart, wake_on_join, memory_limit_mb, disk_limit_gb, imported, script_ack_digest, banner_path, directory, created_at, updated_at ",
			"FROM instances ",
			$tail
		)
	};
}
pub(crate) use instance_select;

#[derive(Debug, FromRow)]
pub struct InstanceRow {
	id: i64,
	owner_id: i64,
	name: String,
	slug: Option<String>,
	loader: String,
	mc_version: String,
	loader_version: Option<String>,
	java_runtime_id: Option<i64>,
	jvm_args: String,
minecraft_args: String,
	memory_min: i64,
	memory_max: i64,
	port: i64,
	upnp_enabled: bool,
	rcon_enabled: bool,
	rcon_port: Option<i64>,
	auto_start: bool,
	crash_restart: bool,
	wake_on_join: bool,
	memory_limit_mb: Option<i64>,
	disk_limit_gb: Option<i64>,
	imported: bool,
	script_ack_digest: Option<String>,
	banner_path: Option<String>,
	directory: String,
	created_at: i64,
	updated_at: i64,
}

impl TryFrom<InstanceRow> for Instance {
	type Error = CommonError;

	fn try_from(row: InstanceRow) -> Result<Self> {
		let loader = Loader::from_str(&row.loader)
			.map_err(|_| CommonError::Other(format!("unknown loader {} on instance {}", row.loader, row.id)))?;
		let directory = PathBuf::from(row.directory);
		// The game reads this file whoever put it there, so the panel shows it too.
		let icon = directory.join(crate::icon::ICON_FILE);
		Ok(Self {
			id: row.id,
			owner_id: row.owner_id,
			slug: row.slug.unwrap_or_else(|| format!("server-{}", row.id)),
			name: row.name,
			loader,
			mc_version: row.mc_version,
			loader_version: row.loader_version,
			java_runtime_id: row.java_runtime_id,
			jvm_args: row.jvm_args,
minecraft_args: row.minecraft_args,
			memory_min_mb: row.memory_min as u32,
			memory_max_mb: row.memory_max as u32,
			port: row.port as u16,
			upnp_enabled: row.upnp_enabled,
			rcon_enabled: row.rcon_enabled,
			rcon_port: row.rcon_port.map(|port| port as u16),
			auto_start: row.auto_start,
			crash_restart: row.crash_restart,
			wake_on_join: row.wake_on_join,
			memory_limit_mb: row.memory_limit_mb.and_then(|mb| u32::try_from(mb).ok()),
			disk_limit_gb: row.disk_limit_gb.and_then(|gb| u32::try_from(gb).ok()),
			imported: row.imported,
			script_ack_digest: row.script_ack_digest,
			icon_path: icon.is_file().then_some(icon),
			banner_path: row.banner_path.map(PathBuf::from),
			directory,
			created_at: DateTime::from_timestamp(row.created_at, 0).unwrap_or_default(),
			updated_at: DateTime::from_timestamp(row.updated_at, 0).unwrap_or_default(),
		})
	}
}

pub async fn fetch(pool: &SqlitePool, id: InstanceId) -> Result<Instance> {
	sqlx::query_as::<_, InstanceRow>(instance_select!("WHERE id = ?"))
		.bind(id)
		.fetch_optional(pool)
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("instance {id}")))?
		.try_into()
}
