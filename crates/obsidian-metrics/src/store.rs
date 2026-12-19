use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use obsidian_common::{CommonError, InstanceId, Result};
use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{FromRow, SqlitePool};
use utoipa::ToSchema;

use crate::bucket::Bucket;
use crate::tiers::{self, MINUTE, TIERS, floor};

const MAX_CONNECTIONS: u32 = 2;
/// Periods are rolled up only after this, so the last minute bucket of a period has landed first.
const ROLLUP_LAG: i64 = 2 * MINUTE;

macro_rules! point_select {
	($rest:literal) => {
		concat!(
			"SELECT at, resolution AS span, cpu_avg, cpu_max, memory_avg, memory_max, players_avg, players_max, tps_avg, tps_min, \
			 mspt_avg, mspt_max FROM samples ",
			$rest
		)
	};
}

/// Bucket averages are weighted by their sample count, so a minute the server ran for a few seconds counts for little.
const ROLLUP: &str = "INSERT OR REPLACE INTO samples (instance_id, resolution, at, samples, cpu_avg, cpu_max, memory_avg, \
	memory_max, players_avg, players_max, tps_avg, tps_min, mspt_avg, mspt_max) \
	SELECT instance_id, ?1, (at / ?1) * ?1, SUM(samples), \
	SUM(cpu_avg * samples) / SUM(samples), MAX(cpu_max), \
	SUM(memory_avg * samples) / SUM(samples), MAX(memory_max), \
	SUM(players_avg * samples) / SUM(CASE WHEN players_avg IS NOT NULL THEN samples END), MAX(players_max), \
	SUM(tps_avg * samples) / SUM(CASE WHEN tps_avg IS NOT NULL THEN samples END), MIN(tps_min), \
	SUM(mspt_avg * samples) / SUM(CASE WHEN mspt_avg IS NOT NULL THEN samples END), MAX(mspt_max) \
	FROM samples WHERE resolution = ?2 AND at >= ?3 AND at < ?4 GROUP BY instance_id, at / ?1";

/// Each server's CPU, memory, players and tick rate over time, downsampled into [`TIERS`].
///
/// It lives in its own file on disk rather than in the panel database, which is held in memory and rewritten whole
/// on every flush.
#[derive(Debug, Clone)]
pub struct MetricsStore {
	pool: SqlitePool,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema, FromRow)]
pub struct Point {
	/// Bucket start, in Unix seconds.
	pub at: i64,
	/// Bucket width in seconds.
	pub span: i64,
	pub cpu_avg: f32,
	pub cpu_max: f32,
	pub memory_avg: i64,
	pub memory_max: i64,
	pub players_avg: Option<f32>,
	pub players_max: Option<i64>,
	pub tps_avg: Option<f32>,
	pub tps_min: Option<f32>,
	pub mspt_avg: Option<f32>,
	pub mspt_max: Option<f32>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct History {
	pub from: i64,
	pub to: i64,
	/// Bucket width chosen for the range, in seconds. The newest points can be finer until they are rolled up.
	pub resolution: i64,
	/// Oldest first. Minutes the server was not running have no point.
	pub points: Vec<Point>,
}

impl MetricsStore {
	/// Opens the history, or starts a new one when the file is unreadable. The broken file is kept beside it.
	/// When no file can be used, the history lives in memory until the panel stops, so the panel still starts.
	pub async fn open(file: &Path) -> Result<Self> {
		let error = match Self::connect(file).await {
			Ok(store) => return Ok(store),
			Err(error) => error,
		};
		let aside = broken_name(file);
		tracing::warn!(%error, file = %file.display(), aside = %aside.display(), "performance history is unreadable, starting a new one");
		let replaced = match tokio::fs::rename(file, &aside).await {
			Ok(()) => {
				let _ = tokio::fs::remove_file(journal(file)).await;
				Self::connect(file).await
			}
			Err(error) => Err(error.into()),
		};
		match replaced {
			Ok(store) => Ok(store),
			Err(error) => {
				tracing::error!(%error, file = %file.display(), "performance history cannot be kept on disk, keeping it in memory until the panel stops");
				Self::connect_memory().await
			}
		}
	}

	async fn connect_memory() -> Result<Self> {
		let pool = SqlitePoolOptions::new()
			.max_connections(1)
			.idle_timeout(None)
			.max_lifetime(None)
			.connect_with(SqliteConnectOptions::new().in_memory(true))
			.await?;
		prepare(&pool).await?;
		Ok(Self { pool })
	}

	async fn connect(file: &Path) -> Result<Self> {
		let pool = SqlitePoolOptions::new()
			.max_connections(MAX_CONNECTIONS)
			.connect_with(
				SqliteConnectOptions::new()
					.filename(file)
					.create_if_missing(true)
					.synchronous(SqliteSynchronous::Normal),
			)
			.await?;
		if let Err(error) = prepare(&pool).await {
			pool.close().await;
			return Err(error);
		}
		Ok(Self { pool })
	}

	pub async fn record(&self, buckets: &[(InstanceId, Bucket)]) -> Result<()> {
		if buckets.is_empty() {
			return Ok(());
		}
		let mut tx = self.pool.begin().await?;
		for (instance, bucket) in buckets {
			sqlx::query(
				"INSERT OR REPLACE INTO samples (instance_id, resolution, at, samples, cpu_avg, cpu_max, memory_avg, memory_max, \
				 players_avg, players_max, tps_avg, tps_min, mspt_avg, mspt_max) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
			)
			.bind(instance)
			.bind(MINUTE)
			.bind(bucket.at)
			.bind(i64::from(bucket.samples.max(1)))
			.bind(bucket.cpu_avg)
			.bind(bucket.cpu_max)
			.bind(saturating_i64(bucket.memory_avg))
			.bind(saturating_i64(bucket.memory_max))
			.bind(bucket.players_avg)
			.bind(bucket.players_max.map(i64::from))
			.bind(bucket.tps_avg)
			.bind(bucket.tps_min)
			.bind(bucket.mspt_avg)
			.bind(bucket.mspt_max)
			.execute(&mut *tx)
			.await?;
		}
		tx.commit().await?;
		Ok(())
	}

	/// Rolls finished periods up into the coarser tiers, then drops buckets past their tier's retention.
	pub async fn maintain(&self, now: i64) -> Result<()> {
		let mut tx = self.pool.begin().await?;
		for pair in TIERS.windows(2) {
			let (fine, coarse) = (pair[0], pair[1]);
			let end = floor(now - ROLLUP_LAG, coarse.resolution);
			let done: Option<i64> = sqlx::query_scalar("SELECT MAX(at) FROM samples WHERE resolution = ?")
				.bind(coarse.resolution)
				.fetch_one(&mut *tx)
				.await?;
			let start = done.map_or(i64::MIN, |at| at + coarse.resolution);
			if start < end {
				sqlx::query(ROLLUP)
					.bind(coarse.resolution)
					.bind(fine.resolution)
					.bind(start)
					.bind(end)
					.execute(&mut *tx)
					.await?;
			}
		}
		for tier in TIERS {
			sqlx::query("DELETE FROM samples WHERE resolution = ? AND at < ?")
				.bind(tier.resolution)
				.bind(now - tier.retention)
				.execute(&mut *tx)
				.await?;
		}
		tx.commit().await?;
		Ok(())
	}

	/// The buckets between `from` and `to`, in Unix seconds, at the finest tier that fits the range.
	pub async fn history(&self, instance: InstanceId, from: i64, to: i64, now: i64) -> Result<History> {
		if from >= to {
			return Err(CommonError::Invalid("the history range must end after it starts".into()));
		}
		let chosen = tiers::pick(from, to, now);
		let mut points = Vec::new();
		let mut cursor = from;
		for index in (0..=chosen).rev() {
			let tier = TIERS[index];
			let end = if index == 0 { to } else { self.covered_until(instance, tier.resolution, cursor, to).await? };
			if cursor < end {
				let rows: Vec<Point> = sqlx::query_as(point_select!(
					"WHERE instance_id = ? AND resolution = ? AND at >= ? AND at < ? ORDER BY at"
				))
				.bind(instance)
				.bind(tier.resolution)
				.bind(cursor)
				.bind(end)
				.fetch_all(&self.pool)
				.await?;
				points.extend(rows);
			}
			cursor = end;
		}
		Ok(History { from, to, resolution: TIERS[chosen].resolution, points })
	}

	/// Where the rolled-up buckets of `resolution` stop, so finer buckets take over from there.
	async fn covered_until(&self, instance: InstanceId, resolution: i64, from: i64, to: i64) -> Result<i64> {
		let last: Option<i64> =
			sqlx::query_scalar("SELECT MAX(at) FROM samples WHERE instance_id = ? AND resolution = ? AND at < ?")
				.bind(instance)
				.bind(resolution)
				.bind(to)
				.fetch_one(&self.pool)
				.await?;
		Ok(last.map_or(from, |at| at + resolution).clamp(from, to))
	}

	pub async fn forget(&self, instance: InstanceId) -> Result<()> {
		sqlx::query("DELETE FROM samples WHERE instance_id = ?").bind(instance).execute(&self.pool).await?;
		Ok(())
	}

	pub async fn close(&self) {
		self.pool.close().await;
	}
}

async fn prepare(pool: &SqlitePool) -> Result<()> {
	let check: String = sqlx::query_scalar("PRAGMA quick_check").fetch_one(pool).await?;
	if check != "ok" {
		return Err(CommonError::Other(format!("integrity check failed: {check}")));
	}
	let mut migrator = sqlx::migrate!("./migrations");
	migrator.set_ignore_missing(true);
	migrator
		.run(pool)
		.await
		.map_err(|error| CommonError::Other(format!("performance history migration failed: {error}")))
}

fn saturating_i64(value: u64) -> i64 {
	i64::try_from(value).unwrap_or(i64::MAX)
}

fn journal(file: &Path) -> PathBuf {
	let mut name = file.as_os_str().to_owned();
	name.push("-journal");
	PathBuf::from(name)
}

fn broken_name(file: &Path) -> PathBuf {
	let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
	let mut name = file.as_os_str().to_owned();
	name.push(format!(".broken-{stamp}"));
	PathBuf::from(name)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
