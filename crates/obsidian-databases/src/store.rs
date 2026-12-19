use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result};
use sqlx::{FromRow, SqlitePool};

use crate::model::DatabaseHost;

const HOST_COLUMNS: &str = "h.id, h.name, h.host, h.port, h.username, h.password, h.public_host, h.max_databases, h.managed, \
	h.created_at, (SELECT COUNT(*) FROM instance_databases d WHERE d.host_id = h.id) AS databases";
const DATABASE_COLUMNS: &str = "id, instance_id, host_id, name, username, password, remote, created_at";

#[derive(Debug, Clone, FromRow)]
pub struct HostRow {
	pub id: i64,
	pub name: String,
	pub host: String,
	pub port: i64,
	pub username: String,
	pub password: String,
	pub public_host: Option<String>,
	pub max_databases: Option<i64>,
	pub managed: bool,
	pub created_at: i64,
	pub databases: i64,
}

impl HostRow {
	pub fn port(&self) -> u16 {
		u16::try_from(self.port).unwrap_or(crate::model::DEFAULT_PORT)
	}

	pub fn address(&self) -> &str {
		self.public_host.as_deref().unwrap_or(&self.host)
	}

	pub fn is_full(&self) -> bool {
		self.max_databases.is_some_and(|max| self.databases >= max)
	}

	pub fn view(&self) -> DatabaseHost {
		DatabaseHost {
			id: self.id,
			name: self.name.clone(),
			host: self.host.clone(),
			port: self.port(),
			username: self.username.clone(),
			public_host: self.public_host.clone(),
			max_databases: self.max_databases.and_then(|max| u32::try_from(max).ok()),
			managed: self.managed,
			databases: u32::try_from(self.databases).unwrap_or(u32::MAX),
			created_at: timestamp(self.created_at),
		}
	}
}

#[derive(Debug, Clone, FromRow)]
pub struct DatabaseRow {
	pub id: i64,
	pub instance_id: InstanceId,
	pub host_id: i64,
	pub name: String,
	pub username: String,
	pub password: String,
	pub remote: String,
	pub created_at: i64,
}

pub struct NewHostRow<'a> {
	pub name: &'a str,
	pub host: &'a str,
	pub port: u16,
	pub username: &'a str,
	pub password: &'a str,
	pub public_host: Option<&'a str>,
	pub max_databases: Option<u32>,
	pub managed: bool,
}

pub fn timestamp(seconds: i64) -> DateTime<Utc> {
	DateTime::from_timestamp(seconds, 0).unwrap_or_default()
}

pub async fn hosts(db: &SqlitePool) -> Result<Vec<HostRow>> {
	Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {HOST_COLUMNS} FROM database_hosts h ORDER BY h.name")))
		.fetch_all(db)
		.await?)
}

pub async fn host(db: &SqlitePool, id: i64) -> Result<HostRow> {
	sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {HOST_COLUMNS} FROM database_hosts h WHERE h.id = ?")))
		.bind(id)
		.fetch_optional(db)
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("database host {id}")))
}

pub async fn managed_host(db: &SqlitePool) -> Result<Option<HostRow>> {
	Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {HOST_COLUMNS} FROM database_hosts h WHERE h.managed = 1")))
		.fetch_optional(db)
		.await?)
}

pub async fn insert_host(db: &SqlitePool, row: &NewHostRow<'_>) -> Result<i64> {
	let id = sqlx::query_scalar(
		"INSERT INTO database_hosts (name, host, port, username, password, public_host, max_databases, managed) \
		 VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
	)
	.bind(row.name)
	.bind(row.host)
	.bind(row.port)
	.bind(row.username)
	.bind(row.password)
	.bind(row.public_host)
	.bind(row.max_databases)
	.bind(row.managed)
	.fetch_one(db)
	.await
	.map_err(duplicate_name)?;
	Ok(id)
}

pub async fn update_host(db: &SqlitePool, id: i64, row: &NewHostRow<'_>) -> Result<()> {
	sqlx::query(
		"UPDATE database_hosts SET name = ?, host = ?, port = ?, username = ?, password = ?, public_host = ?, \
		 max_databases = ?, managed = ? WHERE id = ?",
	)
	.bind(row.name)
	.bind(row.host)
	.bind(row.port)
	.bind(row.username)
	.bind(row.password)
	.bind(row.public_host)
	.bind(row.max_databases)
	.bind(row.managed)
	.bind(id)
	.execute(db)
	.await
	.map_err(duplicate_name)?;
	Ok(())
}

pub async fn release_managed(db: &SqlitePool) -> Result<()> {
	sqlx::query("UPDATE database_hosts SET managed = 0 WHERE managed = 1").execute(db).await?;
	Ok(())
}

pub async fn delete_host(db: &SqlitePool, id: i64) -> Result<()> {
	sqlx::query("DELETE FROM database_hosts WHERE id = ?").bind(id).execute(db).await?;
	Ok(())
}

pub async fn databases(db: &SqlitePool, instance: InstanceId) -> Result<Vec<DatabaseRow>> {
	Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
		"SELECT {DATABASE_COLUMNS} FROM instance_databases WHERE instance_id = ? ORDER BY id"
	)))
	.bind(instance)
	.fetch_all(db)
	.await?)
}

pub async fn database(db: &SqlitePool, instance: InstanceId, id: i64) -> Result<DatabaseRow> {
	sqlx::query_as(sqlx::AssertSqlSafe(format!(
		"SELECT {DATABASE_COLUMNS} FROM instance_databases WHERE instance_id = ? AND id = ?"
	)))
	.bind(instance)
	.bind(id)
	.fetch_optional(db)
	.await?
	.ok_or_else(|| CommonError::NotFound(format!("database {id}")))
}

pub async fn insert_database(db: &SqlitePool, row: &DatabaseRow) -> Result<i64> {
	let id = sqlx::query_scalar(
		"INSERT INTO instance_databases (instance_id, host_id, name, username, password, remote) \
		 VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
	)
	.bind(row.instance_id)
	.bind(row.host_id)
	.bind(&row.name)
	.bind(&row.username)
	.bind(&row.password)
	.bind(&row.remote)
	.fetch_one(db)
	.await?;
	Ok(id)
}

pub async fn set_password(db: &SqlitePool, id: i64, sealed: &str) -> Result<()> {
	sqlx::query("UPDATE instance_databases SET password = ? WHERE id = ?")
		.bind(sealed)
		.bind(id)
		.execute(db)
		.await?;
	Ok(())
}

pub async fn delete_database(db: &SqlitePool, id: i64) -> Result<()> {
	sqlx::query("DELETE FROM instance_databases WHERE id = ?").bind(id).execute(db).await?;
	Ok(())
}

pub async fn limit(db: &SqlitePool, instance: InstanceId) -> Result<Option<u32>> {
	let stored: Option<i64> = sqlx::query_scalar("SELECT max_databases FROM instance_database_limits WHERE instance_id = ?")
		.bind(instance)
		.fetch_optional(db)
		.await?;
	Ok(stored.map(|max| u32::try_from(max).unwrap_or(0)))
}

pub async fn set_limit(db: &SqlitePool, instance: InstanceId, limit: Option<u32>) -> Result<()> {
	match limit {
		Some(limit) => sqlx::query(
			"INSERT INTO instance_database_limits (instance_id, max_databases) VALUES (?, ?) \
			 ON CONFLICT (instance_id) DO UPDATE SET max_databases = excluded.max_databases",
		)
		.bind(instance)
		.bind(limit)
		.execute(db)
		.await?,
		None => sqlx::query("DELETE FROM instance_database_limits WHERE instance_id = ?")
			.bind(instance)
			.execute(db)
			.await?,
	};
	Ok(())
}

pub async fn setting(db: &SqlitePool, key: &str) -> Result<Option<String>> {
	Ok(sqlx::query_scalar("SELECT value FROM settings WHERE key = ?").bind(key).fetch_optional(db).await?)
}

pub async fn set_setting(db: &SqlitePool, key: &str, value: &str) -> Result<()> {
	sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value")
		.bind(key)
		.bind(value)
		.execute(db)
		.await?;
	Ok(())
}

fn duplicate_name(error: sqlx::Error) -> CommonError {
	match &error {
		sqlx::Error::Database(database) if database.is_unique_violation() => {
			CommonError::Conflict("another database host already has this name".into())
		}
		_ => error.into(),
	}
}
