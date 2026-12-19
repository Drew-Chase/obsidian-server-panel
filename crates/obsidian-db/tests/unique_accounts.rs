use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::SqliteConnectOptions;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const BEFORE_UNIQUE_ACCOUNTS: i64 = 19;

async fn legacy_pool() -> SqlitePool {
	let options = SqliteConnectOptions::new().in_memory(true).foreign_keys(true);
	let pool = sqlx::pool::PoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
	MIGRATOR.run_to(BEFORE_UNIQUE_ACCOUNTS, &pool).await.unwrap();
	pool
}

async fn insert(pool: &SqlitePool, username: &str, email: Option<&str>) -> i64 {
	sqlx::query_scalar("INSERT INTO users (username, email, password_hash) VALUES (?, ?, 'x') RETURNING id")
		.bind(username)
		.bind(email)
		.fetch_one(pool)
		.await
		.unwrap()
}

#[tokio::test]
async fn duplicates_are_resolved_and_recorded() {
	let pool = legacy_pool().await;
	let drew = insert(&pool, "drew", Some("drew@example.com")).await;
	let shouty = insert(&pool, "DREW", Some(" DREW@example.com ")).await;
	let older = insert(&pool, "sam", Some("sam@example.com")).await;
	let proven = insert(&pool, "sam2", Some("Sam@Example.com")).await;
	let taken = insert(&pool, "kim", None).await;
	insert(&pool, &format!("kim-{}", taken + 2), None).await;
	let kim = insert(&pool, "KIM", None).await;
	sqlx::query("INSERT INTO security_events (user_id, kind, details) VALUES (?, 'new_ip_login', 'email')")
		.bind(proven)
		.execute(&pool)
		.await
		.unwrap();

	MIGRATOR.run(&pool).await.unwrap();

	let users: Vec<(i64, String, Option<String>, bool)> =
		sqlx::query_as("SELECT id, username, email, email_verified_at IS NOT NULL FROM users ORDER BY id")
			.fetch_all(&pool)
			.await
			.unwrap();
	let find = |id: i64| users.iter().find(|user| user.0 == id).unwrap().clone();
	assert_eq!(find(drew), (drew, "drew".into(), Some("drew@example.com".into()), false));
	assert_eq!(find(shouty), (shouty, format!("DREW-{shouty}"), None, false));
	assert_eq!(find(proven), (proven, "sam2".into(), Some("Sam@Example.com".into()), true));
	assert_eq!(find(older), (older, "sam".into(), None, false));
	assert!(find(kim).1.starts_with(&format!("user-{kim}-")));

	let conflicts: Vec<(i64, Option<i64>, String, String)> =
		sqlx::query_as("SELECT user_id, kept_by, field, previous FROM account_conflicts ORDER BY id")
			.fetch_all(&pool)
			.await
			.unwrap();
	assert_eq!(
		conflicts,
		vec![
			(shouty, Some(drew), "username".into(), "DREW".into()),
			(kim, Some(taken), "username".into(), "KIM".into()),
			(shouty, Some(drew), "email".into(), "DREW@example.com".into()),
			(older, Some(proven), "email".into(), "sam@example.com".into()),
		]
	);

	let notices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE title = 'Confirm your email address'")
		.fetch_one(&pool)
		.await
		.unwrap();
	assert_eq!(notices, 1);
	let duplicate = sqlx::query("UPDATE users SET username = 'Drew' WHERE id = ?").bind(kim).execute(&pool).await;
	assert!(duplicate.unwrap_err().as_database_error().unwrap().is_unique_violation());
}
