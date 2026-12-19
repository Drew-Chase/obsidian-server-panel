use std::time::Duration;

use chrono::Utc;
use obsidian_common::Result;
use sqlx::{AssertSqlSafe, SqlitePool};
use tokio::task::JoinHandle;

use crate::Db;

pub const SECURITY_EVENTS_KEY: &str = "retention_security_events_days";
pub const NOTIFICATIONS_KEY: &str = "retention_notifications_days";
pub const SCHEDULE_RUNS_KEY: &str = "retention_schedule_runs_days";
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;

const DEFAULT_SECURITY_EVENTS_DAYS: u32 = 365;
const DEFAULT_NOTIFICATIONS_DAYS: u32 = 30;
const DEFAULT_SCHEDULE_RUNS_DAYS: u32 = 90;
const UNREAD_NOTIFICATION_FLOOR_DAYS: u32 = 365;
const KEPT_RUNS_PER_SCHEDULE: i64 = 20;
const MAX_RUNS_PER_SCHEDULE: i64 = 1000;
const SPENT_CODE_GRACE_SECS: i64 = SECS_PER_DAY;
const EXPIRED_TOKEN_GRACE_SECS: i64 = 30 * SECS_PER_DAY;
const SETTLED_INVITE_GRACE_SECS: i64 = 30 * SECS_PER_DAY;
const REPORTED_CONFLICT_GRACE_SECS: i64 = 90 * SECS_PER_DAY;
const SECS_PER_DAY: i64 = 24 * 60 * 60;
const BATCH: i64 = 2000;
const FIRST_PASS_DELAY: Duration = Duration::from_secs(60);
const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);

/// How long each kind of record is kept, in days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
	pub security_events_days: u32,
	/// Read notifications. Unread ones last at least a year.
	pub notifications_days: u32,
	pub schedule_runs_days: u32,
}

impl Default for Retention {
	fn default() -> Self {
		Self {
			security_events_days: DEFAULT_SECURITY_EVENTS_DAYS,
			notifications_days: DEFAULT_NOTIFICATIONS_DAYS,
			schedule_runs_days: DEFAULT_SCHEDULE_RUNS_DAYS,
		}
	}
}

impl Retention {
	pub async fn load(pool: &SqlitePool) -> Result<Self> {
		let defaults = Self::default();
		Ok(Self {
			security_events_days: stored_days(pool, SECURITY_EVENTS_KEY, defaults.security_events_days).await?,
			notifications_days: stored_days(pool, NOTIFICATIONS_KEY, defaults.notifications_days).await?,
			schedule_runs_days: stored_days(pool, SCHEDULE_RUNS_KEY, defaults.schedule_runs_days).await?,
		})
	}
}

async fn stored_days(pool: &SqlitePool, key: &str, default: u32) -> Result<u32> {
	let stored: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?").bind(key).fetch_optional(pool).await?;
	Ok(stored
		.and_then(|value| value.trim().parse().ok())
		.map_or(default, |days: u32| days.clamp(MIN_RETENTION_DAYS, MAX_RETENTION_DAYS)))
}

/// Rows removed by one pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pruned {
	pub security_events: u64,
	pub notifications: u64,
	pub schedule_runs: u64,
	pub sessions: u64,
	pub tokens: u64,
	pub codes: u64,
	pub invites: u64,
	pub account_conflicts: u64,
}

impl Pruned {
	pub fn total(&self) -> u64 {
		self.security_events
			+ self.notifications
			+ self.schedule_runs
			+ self.sessions
			+ self.tokens
			+ self.codes
			+ self.invites
			+ self.account_conflicts
	}
}

fn days_ago(now: i64, days: u32) -> i64 {
	now - i64::from(days) * SECS_PER_DAY
}

/// Only constant table names and conditions reach the format string; every value is bound.
/// Deletes in batches so a large backlog never holds the single in-memory database for long.
async fn purge(pool: &SqlitePool, table: &str, condition: &str, binds: &[i64]) -> Result<u64> {
	let sql = format!("DELETE FROM {table} WHERE id IN (SELECT id FROM {table} WHERE {condition} LIMIT {BATCH})");
	let mut removed = 0;
	loop {
		let query = binds.iter().fold(sqlx::query(AssertSqlSafe(sql.as_str())), |query, bind| query.bind(*bind));
		let batch = query.execute(pool).await?.rows_affected();
		removed += batch;
		if batch < BATCH as u64 {
			return Ok(removed);
		}
		tokio::task::yield_now().await;
	}
}

const RANKED_RUNS: &str =
	"SELECT id, row_number() OVER (PARTITION BY schedule_id ORDER BY id DESC) AS position FROM schedule_runs";
/// `previous_run_failed` reads the newest settled run, which may sit behind any number of missed ones.
const NOT_LAST_SETTLED: &str = "id NOT IN (SELECT MAX(id) FROM schedule_runs WHERE status IN ('succeeded', 'failed') GROUP BY schedule_id)";

impl Db {
	pub async fn prune(&self) -> Result<Pruned> {
		let retention = Retention::load(self.pool()).await?;
		self.prune_with(&retention, Utc::now().timestamp()).await
	}

	pub async fn prune_with(&self, retention: &Retention, now: i64) -> Result<Pruned> {
		let pool = self.pool();
		let spent = now - SPENT_CODE_GRACE_SECS;
		let unread_days = retention.notifications_days.max(UNREAD_NOTIFICATION_FLOOR_DAYS);
		let mut pruned = Pruned {
			security_events: purge(pool, "security_events", "created_at < ?", &[days_ago(now, retention.security_events_days)]).await?,
			notifications: purge(
				pool,
				"notifications",
				"(read_at IS NOT NULL AND created_at < ?) OR created_at < ?",
				&[days_ago(now, retention.notifications_days), days_ago(now, unread_days)],
			)
			.await?,
			sessions: purge(pool, "sessions", "expires_at < ?", &[now]).await?,
			tokens: purge(pool, "api_tokens", "expires_at IS NOT NULL AND expires_at < ?", &[now - EXPIRED_TOKEN_GRACE_SECS]).await?,
			invites: purge(
				pool,
				"invites",
				"COALESCE(used_at, expires_at) < ?",
				&[now - SETTLED_INVITE_GRACE_SECS],
			)
			.await?,
			account_conflicts: purge(
				pool,
				"account_conflicts",
				"reported_at IS NOT NULL AND reported_at < ?",
				&[now - REPORTED_CONFLICT_GRACE_SECS],
			)
			.await?,
			..Pruned::default()
		};
		for table in ["password_resets", "email_verification_codes", "email_verifications"] {
			pruned.codes += purge(pool, table, "expires_at < ? OR (used_at IS NOT NULL AND used_at < ?)", &[spent, spent]).await?;
		}
		pruned.schedule_runs = self.prune_schedule_runs(retention, now).await?;
		Ok(pruned)
	}

	async fn prune_schedule_runs(&self, retention: &Retention, now: i64) -> Result<u64> {
		let pool = self.pool();
		let aged = format!(
			"status <> 'running' AND started_at < ? AND {NOT_LAST_SETTLED} AND id NOT IN (SELECT id FROM ({RANKED_RUNS}) WHERE position <= ?)"
		);
		let capped =
			format!("status <> 'running' AND {NOT_LAST_SETTLED} AND id IN (SELECT id FROM ({RANKED_RUNS}) WHERE position > ?)");
		let cutoff = days_ago(now, retention.schedule_runs_days);
		Ok(purge(pool, "schedule_runs", &aged, &[cutoff, KEPT_RUNS_PER_SCHEDULE]).await?
			+ purge(pool, "schedule_runs", &capped, &[MAX_RUNS_PER_SCHEDULE]).await?)
	}

	pub fn spawn_pruner(&self) -> JoinHandle<()> {
		let db = self.clone();
		tokio::spawn(async move {
			let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + FIRST_PASS_DELAY, PRUNE_EVERY);
			loop {
				ticker.tick().await;
				match db.prune().await {
					Ok(pruned) if pruned.total() == 0 => {}
					Ok(pruned) => tracing::info!(?pruned, "pruned old records"),
					Err(error) => tracing::warn!(%error, "could not prune old records"),
				}
			}
		})
	}
}
