use std::time::Duration;

use chrono::Utc;
use obsidian_common::{EventBus, InstanceId, Result};
use obsidian_db::Db;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::model::{
	ActivityActor, ActivityEntry, ActivityFilter, ActivityPage, DEFAULT_PAGE_SIZE, DEFAULT_RETENTION_DAYS, MAX_PAGE_SIZE,
	MAX_RETENTION_DAYS, MIN_RETENTION_DAYS, NewActivity, RETENTION_KEY,
};

const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);
const SECS_PER_DAY: i64 = 24 * 60 * 60;
const SELECT_ENTRIES: &str = "SELECT a.id, a.instance_id, COALESCE(i.name, a.instance_name) AS instance_name, a.user_id, \
	a.username, a.source, a.ip, a.action, a.target, a.details, a.created_at \
	FROM activity_log a LEFT JOIN instances i ON i.id = a.instance_id WHERE 1 = 1";

pub fn activity_topic(instance: InstanceId) -> String {
	format!("instance.{instance}.activity")
}

#[derive(Clone)]
pub struct ActivityLog {
	db: Db,
	bus: EventBus,
}

impl ActivityLog {
	pub fn new(db: Db, bus: EventBus) -> Self {
		Self { db, bus }
	}

	fn pool(&self) -> &SqlitePool {
		self.db.pool()
	}

	/// Writes in the background, so a failed write never fails the action it describes.
	pub fn record(&self, entry: NewActivity) {
		let action = entry.action.as_str();
		let Ok(runtime) = Handle::try_current() else {
			tracing::warn!(action, "dropped an activity entry written outside the runtime");
			return;
		};
		let log = self.clone();
		runtime.spawn(async move {
			if let Err(error) = log.insert(entry).await {
				tracing::warn!(%error, action, "could not write an activity entry");
			}
		});
	}

	pub async fn insert(&self, entry: NewActivity) -> Result<i64> {
		let id: i64 = sqlx::query_scalar(
			"INSERT INTO activity_log (instance_id, instance_name, user_id, username, source, ip, action, target, details) \
			VALUES (?, COALESCE(?, (SELECT name FROM instances WHERE id = ?)), ?, ?, ?, ?, ?, ?, ?) RETURNING id",
		)
		.bind(entry.instance_id)
		.bind(&entry.instance_name)
		.bind(entry.instance_id)
		.bind(entry.actor.user_id)
		.bind(&entry.actor.username)
		.bind(entry.actor.source.as_str())
		.bind(&entry.actor.ip)
		.bind(entry.action.as_str())
		.bind(&entry.target)
		.bind(&entry.details)
		.fetch_one(self.pool())
		.await?;
		if let Some(instance) = entry.instance_id {
			self.bus.publish_bulk(None, activity_topic(instance), serde_json::json!({ "id": id }));
		}
		Ok(id)
	}

	pub async fn list(&self, filter: &ActivityFilter) -> Result<ActivityPage> {
		let limit = filter.limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
		let mut query = QueryBuilder::<Sqlite>::new(SELECT_ENTRIES);
		push_filters(&mut query, filter);
		query.push(" ORDER BY a.id DESC LIMIT ").push_bind(i64::from(limit) + 1);
		let mut entries: Vec<ActivityEntry> = query.build_query_as().fetch_all(self.pool()).await?;
		let next_cursor = if entries.len() > limit as usize {
			entries.truncate(limit as usize);
			entries.last().map(|entry| entry.id)
		} else {
			None
		};
		Ok(ActivityPage { entries, next_cursor })
	}

	/// Everyone who has an entry, for the user filter.
	pub async fn actors(&self, instance: Option<InstanceId>) -> Result<Vec<ActivityActor>> {
		let mut query = QueryBuilder::<Sqlite>::new(
			"SELECT a.user_id, COALESCE(u.username, MAX(a.username)) AS username FROM activity_log a \
			LEFT JOIN users u ON u.id = a.user_id WHERE a.user_id IS NOT NULL",
		);
		if let Some(instance) = instance {
			query.push(" AND a.instance_id = ").push_bind(instance);
		}
		query.push(" GROUP BY a.user_id ORDER BY username COLLATE NOCASE");
		Ok(query.build_query_as().fetch_all(self.pool()).await?)
	}

	pub async fn retention_days(&self) -> Result<u32> {
		let stored: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
			.bind(RETENTION_KEY)
			.fetch_optional(self.pool())
			.await?;
		Ok(stored
			.and_then(|value| value.trim().parse().ok())
			.map_or(DEFAULT_RETENTION_DAYS, |days: u32| days.clamp(MIN_RETENTION_DAYS, MAX_RETENTION_DAYS)))
	}

	pub async fn prune_older_than(&self, cutoff: i64) -> Result<u64> {
		let result = sqlx::query("DELETE FROM activity_log WHERE created_at < ?").bind(cutoff).execute(self.pool()).await?;
		Ok(result.rows_affected())
	}

	pub async fn prune(&self) -> Result<u64> {
		let days = i64::from(self.retention_days().await?);
		self.prune_older_than(Utc::now().timestamp() - days * SECS_PER_DAY).await
	}

	pub fn spawn_pruner(&self) -> JoinHandle<()> {
		let log = self.clone();
		tokio::spawn(async move {
			let mut ticker = tokio::time::interval(PRUNE_EVERY);
			loop {
				ticker.tick().await;
				match log.prune().await {
					Ok(0) => {}
					Ok(removed) => tracing::info!(removed, "pruned old activity entries"),
					Err(error) => tracing::warn!(%error, "could not prune the activity log"),
				}
			}
		})
	}
}

fn push_filters(query: &mut QueryBuilder<Sqlite>, filter: &ActivityFilter) {
	if let Some(instance) = filter.instance_id {
		query.push(" AND a.instance_id = ").push_bind(instance);
	}
	if let Some(user) = filter.user_id {
		query.push(" AND a.user_id = ").push_bind(user);
	}
	if let Some(category) = filter.category.as_deref().filter(|value| !value.is_empty()) {
		query.push(" AND a.action LIKE ").push_bind(format!("{}.%", escape_like(category))).push(" ESCAPE '\\'");
	}
	if let Some(action) = filter.action.as_deref().filter(|value| !value.is_empty()) {
		query.push(" AND a.action = ").push_bind(action.to_owned());
	}
	if let Some(source) = filter.source {
		query.push(" AND a.source = ").push_bind(source.as_str());
	}
	if let Some(search) = filter.search.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
		let pattern = format!("%{}%", escape_like(search));
		query.push(" AND (a.target LIKE ").push_bind(pattern.clone()).push(" ESCAPE '\\'");
		query.push(" OR a.details LIKE ").push_bind(pattern.clone()).push(" ESCAPE '\\'");
		query.push(" OR a.username LIKE ").push_bind(pattern).push(" ESCAPE '\\')");
	}
	if let Some(since) = filter.since {
		query.push(" AND a.created_at >= ").push_bind(since);
	}
	if let Some(until) = filter.until {
		query.push(" AND a.created_at < ").push_bind(until);
	}
	if let Some(before) = filter.before {
		query.push(" AND a.id < ").push_bind(before);
	}
}

fn escape_like(value: &str) -> String {
	value.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}
