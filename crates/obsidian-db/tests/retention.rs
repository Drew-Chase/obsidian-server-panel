use obsidian_common::Paths;
use obsidian_db::{Db, NOTIFICATIONS_KEY, Retention, SCHEDULE_RUNS_KEY, SECURITY_EVENTS_KEY};
use sqlx::SqlitePool;

const DAY: i64 = 24 * 60 * 60;
const NOW: i64 = 2_000_000_000;

async fn open(name: &str) -> (Db, std::path::PathBuf) {
	let dir = std::env::temp_dir().join(format!("obsidian-db-retention-{name}-{}", std::process::id()));
	let _ = std::fs::remove_dir_all(&dir);
	(Db::open(&Paths::new(&dir).unwrap()).await.unwrap(), dir)
}

async fn count(pool: &SqlitePool, table: &str) -> i64 {
	sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}"))).fetch_one(pool).await.unwrap()
}

async fn user(pool: &SqlitePool) -> i64 {
	sqlx::query_scalar("INSERT INTO users (username, password_hash) VALUES ('drew', 'x') RETURNING id")
		.fetch_one(pool)
		.await
		.unwrap()
}

#[tokio::test]
async fn events_and_notifications_expire_by_age() {
	let (db, dir) = open("events").await;
	let pool = db.pool();
	let owner = user(pool).await;
	for age in [1, 40, 400] {
		sqlx::query("INSERT INTO security_events (user_id, kind, created_at) VALUES (?, 'login', ?)")
			.bind(owner)
			.bind(NOW - age * DAY)
			.execute(pool)
			.await
			.unwrap();
	}
	for (age, read) in [(5, None), (5, Some(NOW)), (60, Some(NOW)), (60, None), (500, None)] {
		sqlx::query("INSERT INTO notifications (user_id, kind, title, read_at, created_at) VALUES (?, 'info', 't', ?, ?)")
			.bind(owner)
			.bind(read)
			.bind(NOW - age * DAY)
			.execute(pool)
			.await
			.unwrap();
	}

	let pruned = db.prune_with(&Retention::default(), NOW).await.unwrap();

	assert_eq!(pruned.security_events, 1);
	assert_eq!(count(pool, "security_events").await, 2);
	assert_eq!(pruned.notifications, 2);
	let remaining: Vec<i64> = sqlx::query_scalar("SELECT created_at FROM notifications ORDER BY created_at DESC")
		.fetch_all(pool)
		.await
		.unwrap();
	assert_eq!(remaining, vec![NOW - 5 * DAY, NOW - 5 * DAY, NOW - 60 * DAY]);
	let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn spent_credentials_are_removed_and_live_ones_stay() {
	let (db, dir) = open("credentials").await;
	let pool = db.pool();
	let owner = user(pool).await;
	for (hash, expires, used) in [("live", NOW + DAY, None), ("lapsed", NOW - 2 * DAY, None), ("spent", NOW + DAY, Some(NOW - 2 * DAY))] {
		sqlx::query("INSERT INTO password_resets (user_id, token_hash, expires_at, used_at) VALUES (?, ?, ?, ?)")
			.bind(owner)
			.bind(hash)
			.bind(expires)
			.bind(used)
			.execute(pool)
			.await
			.unwrap();
	}
	for (hash, expires) in [("old-session", NOW - 1), ("new-session", NOW + DAY)] {
		sqlx::query("INSERT INTO sessions (user_id, token_hash, expires_at) VALUES (?, ?, ?)")
			.bind(owner)
			.bind(hash)
			.bind(expires)
			.execute(pool)
			.await
			.unwrap();
	}
	for (hash, expires) in [("never", None), ("recent", Some(NOW - DAY)), ("stale", Some(NOW - 40 * DAY))] {
		sqlx::query("INSERT INTO api_tokens (user_id, name, token_hash, expires_at) VALUES (?, 'n', ?, ?)")
			.bind(owner)
			.bind(hash)
			.bind(expires)
			.execute(pool)
			.await
			.unwrap();
	}
	for (hash, expires, used) in [("pending", NOW + DAY, None), ("lapsed", NOW - 40 * DAY, None), ("claimed", NOW + DAY, Some(NOW - 40 * DAY))] {
		sqlx::query("INSERT INTO invites (token_hash, expires_at, used_at) VALUES (?, ?, ?)")
			.bind(hash)
			.bind(expires)
			.bind(used)
			.execute(pool)
			.await
			.unwrap();
	}

	let pruned = db.prune_with(&Retention::default(), NOW).await.unwrap();

	assert_eq!((pruned.codes, pruned.sessions, pruned.tokens, pruned.invites), (2, 1, 1, 2));
	assert_eq!(count(pool, "password_resets").await, 1);
	assert_eq!(count(pool, "sessions").await, 1);
	assert_eq!(count(pool, "api_tokens").await, 2);
	assert_eq!(count(pool, "invites").await, 1);
	let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn schedule_runs_keep_recent_history_and_running_runs() {
	let (db, dir) = open("runs").await;
	let pool = db.pool();
	let owner = user(pool).await;
	let instance: i64 = sqlx::query_scalar(
		"INSERT INTO instances (owner_id, name, loader, mc_version, directory) VALUES (?, 'a', 'vanilla', '1.21', '/x') RETURNING id",
	)
	.bind(owner)
	.fetch_one(pool)
	.await
	.unwrap();
	let schedule: i64 = sqlx::query_scalar(
		"INSERT INTO schedules (instance_id, name, schedule_json, actions_json) VALUES (?, 's', '{}', '[]') RETURNING id",
	)
	.bind(instance)
	.fetch_one(pool)
	.await
	.unwrap();
	for index in 0..30 {
		sqlx::query("INSERT INTO schedule_runs (schedule_id, started_at, status) VALUES (?, ?, 'succeeded')")
			.bind(schedule)
			.bind(NOW - 200 * DAY + index)
			.execute(pool)
			.await
			.unwrap();
	}
	sqlx::query("INSERT INTO schedule_runs (schedule_id, started_at, status) VALUES (?, ?, 'running')")
		.bind(schedule)
		.bind(NOW - 300 * DAY)
		.execute(pool)
		.await
		.unwrap();

	let pruned = db.prune_with(&Retention::default(), NOW).await.unwrap();

	assert_eq!(pruned.schedule_runs, 11);
	assert_eq!(count(pool, "schedule_runs").await, 20);
	let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_last_settled_run_outlives_missed_ones() {
	let (db, dir) = open("settled").await;
	let pool = db.pool();
	let owner = user(pool).await;
	let instance: i64 = sqlx::query_scalar(
		"INSERT INTO instances (owner_id, name, loader, mc_version, directory) VALUES (?, 'a', 'vanilla', '1.21', '/x') RETURNING id",
	)
	.bind(owner)
	.fetch_one(pool)
	.await
	.unwrap();
	let schedule: i64 = sqlx::query_scalar(
		"INSERT INTO schedules (instance_id, name, schedule_json, actions_json) VALUES (?, 's', '{}', '[]') RETURNING id",
	)
	.bind(instance)
	.fetch_one(pool)
	.await
	.unwrap();
	for (index, status) in std::iter::once("failed").chain(std::iter::repeat_n("missed", 1100)).enumerate() {
		sqlx::query("INSERT INTO schedule_runs (schedule_id, started_at, status) VALUES (?, ?, ?)")
			.bind(schedule)
			.bind(NOW - 200 * DAY + index as i64)
			.bind(status)
			.execute(pool)
			.await
			.unwrap();
	}

	db.prune_with(&Retention::default(), NOW).await.unwrap();

	let failed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM schedule_runs WHERE status = 'failed'").fetch_one(pool).await.unwrap();
	assert_eq!(failed, 1);
	assert_eq!(count(pool, "schedule_runs").await, 21);
	let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn schedule_runs_are_capped_per_schedule() {
	let (db, dir) = open("cap").await;
	let pool = db.pool();
	let owner = user(pool).await;
	let instance: i64 = sqlx::query_scalar(
		"INSERT INTO instances (owner_id, name, loader, mc_version, directory) VALUES (?, 'a', 'vanilla', '1.21', '/x') RETURNING id",
	)
	.bind(owner)
	.fetch_one(pool)
	.await
	.unwrap();
	let schedule: i64 = sqlx::query_scalar(
		"INSERT INTO schedules (instance_id, name, schedule_json, actions_json) VALUES (?, 's', '{}', '[]') RETURNING id",
	)
	.bind(instance)
	.fetch_one(pool)
	.await
	.unwrap();
	sqlx::query(
		"WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 2499) \
		 INSERT INTO schedule_runs (schedule_id, started_at, status) SELECT ?, ? + i, 'succeeded' FROM n",
	)
	.bind(schedule)
	.bind(NOW - 1000)
	.execute(pool)
	.await
	.unwrap();

	let pruned = db.prune_with(&Retention::default(), NOW).await.unwrap();

	assert_eq!(pruned.schedule_runs, 1500);
	assert_eq!(count(pool, "schedule_runs").await, 1000);
	let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn retention_reads_settings_and_clamps() {
	let (db, dir) = open("settings").await;
	let pool = db.pool();
	assert_eq!(Retention::load(pool).await.unwrap(), Retention::default());
	for (key, value) in [(SECURITY_EVENTS_KEY, "30"), (NOTIFICATIONS_KEY, "0"), (SCHEDULE_RUNS_KEY, "soon")] {
		sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?)").bind(key).bind(value).execute(pool).await.unwrap();
	}
	let loaded = Retention::load(pool).await.unwrap();
	assert_eq!(loaded.security_events_days, 30);
	assert_eq!(loaded.notifications_days, 1);
	assert_eq!(loaded.schedule_runs_days, Retention::default().schedule_runs_days);
	let _ = std::fs::remove_dir_all(&dir);
}
