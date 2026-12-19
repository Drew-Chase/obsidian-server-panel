use std::str::FromStr;

use chrono::Utc;
use obsidian_common::{EventBus, Paths, Result};
use obsidian_db::Db;
use strum::IntoEnumIterator;
use tempfile::TempDir;

use crate::{Action, ActivityFilter, ActivityLog, Actor, NewActivity, RETENTION_KEY, Source, category_of};

async fn setup() -> Result<(TempDir, Db, ActivityLog)> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path())?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (id, username, password_hash) VALUES (1, 'alex', 'hash'), (2, 'sam', 'hash')")
		.execute(db.pool())
		.await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
		 VALUES (1, 1, 'Survival', 'vanilla', '1.21.4', 'instances/1'), (2, 1, 'Creative', 'paper', '1.21.4', 'instances/2')",
	)
	.execute(db.pool())
	.await?;
	let log = ActivityLog::new(db.clone(), EventBus::new());
	Ok((dir, db, log))
}

fn alex() -> Actor {
	Actor::user(1, "alex", Source::Panel, Some("10.0.0.5".into()))
}

fn sam() -> Actor {
	Actor::user(2, "sam", Source::Sftp, None)
}

#[test]
fn every_action_round_trips_and_has_a_category() {
	for action in Action::iter() {
		assert_eq!(Action::from_str(action.as_str()).ok(), Some(action));
		assert_eq!(serde_json::to_value(action).ok(), Some(serde_json::Value::String(action.as_str().into())));
		assert!(action.as_str().contains('.'));
		assert!(!action.category().is_empty());
	}
	assert_eq!(category_of("files.delete"), "files");
}

#[tokio::test]
async fn filters_by_server_user_category_and_search() -> Result<()> {
	let (_dir, _db, log) = setup().await?;
	log.insert(NewActivity::new(1, alex(), Action::PowerStart)).await?;
	log.insert(NewActivity::new(1, sam(), Action::FilesDelete).target("world/region/r.0.0.mca")).await?;
	log.insert(NewActivity::new(2, alex(), Action::ConsoleCommand).target("say 100% done")).await?;
	log.insert(NewActivity::new(1, Actor::schedule(), Action::BackupsCreate).target("Nightly")).await?;

	let all = log.list(&ActivityFilter::default()).await?;
	assert_eq!(all.entries.len(), 4);
	assert_eq!(all.entries[0].action, "backups.create");
	assert_eq!(all.entries[0].source, "schedule");
	assert_eq!(all.entries[3].instance_name.as_deref(), Some("Survival"));
	assert_eq!(all.entries[3].ip.as_deref(), Some("10.0.0.5"));

	let server = log.list(&ActivityFilter { instance_id: Some(1), ..ActivityFilter::default() }).await?;
	assert_eq!(server.entries.len(), 3);

	let by_user = log.list(&ActivityFilter { user_id: Some(1), ..ActivityFilter::default() }).await?;
	assert_eq!(by_user.entries.len(), 2);

	let files = log.list(&ActivityFilter { category: Some("files".into()), ..ActivityFilter::default() }).await?;
	assert_eq!(files.entries.len(), 1);
	assert_eq!(files.entries[0].username.as_deref(), Some("sam"));

	let literal = log.list(&ActivityFilter { search: Some("100%".into()), ..ActivityFilter::default() }).await?;
	assert_eq!(literal.entries.len(), 1);
	let wildcard = log.list(&ActivityFilter { search: Some("%".into()), ..ActivityFilter::default() }).await?;
	assert_eq!(wildcard.entries.len(), 1);

	let sftp = log.list(&ActivityFilter { source: Some(Source::Sftp), ..ActivityFilter::default() }).await?;
	assert_eq!(sftp.entries.len(), 1);
	Ok(())
}

#[tokio::test]
async fn pages_with_a_cursor() -> Result<()> {
	let (_dir, _db, log) = setup().await?;
	for line in 0..5 {
		log.insert(NewActivity::new(1, alex(), Action::ConsoleCommand).target(format!("say {line}"))).await?;
	}
	let first = log.list(&ActivityFilter { limit: Some(2), ..ActivityFilter::default() }).await?;
	assert_eq!(first.entries.len(), 2);
	let cursor = first.next_cursor.expect("more pages");
	let second = log.list(&ActivityFilter { limit: Some(2), before: Some(cursor), ..ActivityFilter::default() }).await?;
	assert_eq!(second.entries[0].target.as_deref(), Some("say 2"));
	let last = log
		.list(&ActivityFilter { limit: Some(2), before: second.next_cursor, ..ActivityFilter::default() })
		.await?;
	assert_eq!(last.entries.len(), 1);
	assert_eq!(last.next_cursor, None);
	Ok(())
}

#[tokio::test]
async fn entries_outlive_deleted_servers_and_users() -> Result<()> {
	let (_dir, db, log) = setup().await?;
	log.insert(NewActivity::new(2, sam(), Action::MembersAdd).target("alex")).await?;
	sqlx::query("DELETE FROM instances WHERE id = 2").execute(db.pool()).await?;
	sqlx::query("DELETE FROM users WHERE id = 2").execute(db.pool()).await?;
	log.insert(NewActivity::detached("Creative", alex(), Action::InstanceDelete)).await?;

	let page = log.list(&ActivityFilter::default()).await?;
	assert_eq!(page.entries.len(), 2);
	let deletion = &page.entries[0];
	assert_eq!((deletion.instance_id, deletion.instance_name.as_deref()), (None, Some("Creative")));
	let added = &page.entries[1];
	assert_eq!(added.instance_id, None);
	assert_eq!(added.instance_name.as_deref(), Some("Creative"));
	assert_eq!(added.user_id, None);
	assert_eq!(added.username.as_deref(), Some("sam"));
	Ok(())
}

#[tokio::test]
async fn prunes_entries_older_than_the_retention() -> Result<()> {
	let (_dir, db, log) = setup().await?;
	let old = log.insert(NewActivity::new(1, alex(), Action::PowerStop)).await?;
	log.insert(NewActivity::new(1, alex(), Action::PowerStart)).await?;
	let ninety_one_days_ago = Utc::now().timestamp() - 91 * 24 * 60 * 60;
	sqlx::query("UPDATE activity_log SET created_at = ? WHERE id = ?")
		.bind(ninety_one_days_ago)
		.bind(old)
		.execute(db.pool())
		.await?;

	assert_eq!(log.retention_days().await?, 90);
	assert_eq!(log.prune().await?, 1);
	assert_eq!(log.list(&ActivityFilter::default()).await?.entries.len(), 1);

	sqlx::query("INSERT INTO settings (key, value) VALUES (?, '0')").bind(RETENTION_KEY).execute(db.pool()).await?;
	assert_eq!(log.retention_days().await?, 1);
	Ok(())
}

#[tokio::test]
async fn lists_everyone_with_entries() -> Result<()> {
	let (_dir, _db, log) = setup().await?;
	log.insert(NewActivity::new(1, sam(), Action::FilesWrite)).await?;
	log.insert(NewActivity::new(2, alex(), Action::PowerStart)).await?;
	log.insert(NewActivity::new(1, Actor::system(), Action::PowerRestart)).await?;
	let everyone = log.actors(None).await?;
	let names: Vec<&str> = everyone.iter().map(|actor| actor.username.as_str()).collect();
	assert_eq!(names, ["alex", "sam"]);
	let survival = log.actors(Some(1)).await?;
	assert_eq!(survival.len(), 1);
	assert_eq!(survival[0].user_id, 2);
	Ok(())
}

#[test]
fn long_targets_are_clipped() {
	let entry = NewActivity::new(1, alex(), Action::ConsoleCommand).target("x".repeat(5000));
	assert_eq!(entry.target.map(|target| target.chars().count()), Some(1025));
}
