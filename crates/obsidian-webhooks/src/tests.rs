use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use obsidian_auth::SecretBox;
use obsidian_common::{CommonError, Event, EventTracker, Paths, Result};
use obsidian_db::Db;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::listener::notice_for;
use crate::model::{NewWebhook, WebhookEvent, WebhookFormat, WebhookPatch};
use crate::notice::Detail;
use crate::service::{Author, TestOutcome, WebhookService};

const ADMIN: Author = Author { user_id: 1, is_admin: true };
const MEMBER: Author = Author { user_id: 2, is_admin: false };

async fn setup() -> Result<(TempDir, Db, Arc<WebhookService>)> {
	let dir = tempfile::tempdir()?;
	let db = Db::open(&Paths::new(dir.path())?).await?;
	sqlx::query("INSERT INTO users (id, username, password_hash) VALUES (1, 'admin', 'hash'), (2, 'member', 'hash')")
		.execute(db.pool())
		.await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (1, 2, 'Survival', 'vanilla', '1.21.4', 'instances/1')",
	)
	.execute(db.pool())
	.await?;
	let service = WebhookService::new(db.clone(), SecretBox::from_key([9; 32]), Arc::new(|| Some("https://panel.example.com".into())))?;
	Ok((dir, db, service))
}

/// Answers every request with `status` and keeps the bodies it received.
async fn receiver(status: u16) -> Result<(String, Arc<Mutex<Vec<Value>>>)> {
	let listener = TcpListener::bind("127.0.0.1:0").await?;
	let url = format!("http://localhost:{}/hooks/abc/SECRET", listener.local_addr()?.port());
	let bodies = Arc::new(Mutex::new(Vec::new()));
	let kept = Arc::clone(&bodies);
	tokio::spawn(async move {
		while let Ok((mut socket, _)) = listener.accept().await {
			let mut request = Vec::new();
			let mut buffer = [0; 4096];
			let body = loop {
				let Ok(read) = socket.read(&mut buffer).await else { break None };
				if read == 0 {
					break None;
				}
				request.extend_from_slice(&buffer[..read]);
				let text = String::from_utf8_lossy(&request);
				let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
				let length = head
					.lines()
					.find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|value| value.trim().to_owned()))
					.and_then(|value| value.parse::<usize>().ok())
					.unwrap_or(0);
				if body.len() >= length {
					break Some(body.to_owned());
				}
			};
			if let Some(body) = body.and_then(|body| serde_json::from_str(&body).ok()) {
				kept.lock().expect("bodies lock").push(body);
			}
			let reply = format!("HTTP/1.1 {status} Status\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
			let _ = socket.write_all(reply.as_bytes()).await;
		}
	});
	Ok((url, bodies))
}

fn new_hook(url: &str) -> NewWebhook {
	NewWebhook {
		name: "  Alerts ".into(),
		format: WebhookFormat::Discord,
		url: url.into(),
		events: vec![WebhookEvent::PlayerJoined, WebhookEvent::ServerStarted, WebhookEvent::PlayerJoined],
		templates: BTreeMap::from([(WebhookEvent::PlayerJoined, "{{ player }} is here".into()), (WebhookEvent::ServerStarted, " ".into())]),
		enabled: true,
	}
}

#[tokio::test]
async fn members_cannot_point_webhooks_at_private_addresses() -> Result<()> {
	let (_dir, _db, service) = setup().await?;
	for url in ["http://127.0.0.1:8080/hook", "http://localhost/hook", "http://[::1]/hook", "http://10.0.0.4/hook"] {
		let refused = service.create(1, MEMBER, new_hook(url)).await;
		assert!(matches!(refused, Err(CommonError::Forbidden(_))), "{url} should be refused");
	}
	let saved = service.create(1, ADMIN, new_hook("http://127.0.0.1:8080/hook/SECRET")).await?;
	assert!(saved.private_allowed);
	assert_eq!(saved.name, "Alerts");
	assert_eq!(saved.events, [WebhookEvent::ServerStarted, WebhookEvent::PlayerJoined]);
	assert_eq!(saved.templates.len(), 1);
	assert!(!saved.url_hint.contains("SECRET"));

	let renamed = service.update(1, saved.id, MEMBER, WebhookPatch { name: Some("Ops".into()), ..WebhookPatch::default() }).await?;
	assert!(renamed.private_allowed, "keeping the address keeps the administrator's approval");
	let moved = service.update(1, saved.id, MEMBER, WebhookPatch { url: Some("http://192.168.1.2/x".into()), ..WebhookPatch::default() }).await;
	assert!(matches!(moved, Err(CommonError::Forbidden(_))));
	assert!(service.update(2, saved.id, ADMIN, WebhookPatch::default()).await.is_err(), "another server's id is not found");
	Ok(())
}

#[tokio::test]
async fn tests_send_the_template_and_record_the_delivery() -> Result<()> {
	let (_dir, db, service) = setup().await?;
	let (url, bodies) = receiver(204).await?;
	let hook = service.create(1, ADMIN, new_hook(&url)).await?;
	let sealed: String = sqlx::query_scalar("SELECT url_sealed FROM webhooks WHERE id = ?").bind(hook.id).fetch_one(db.pool()).await?;
	assert!(!sealed.contains("SECRET"), "the address is stored sealed");

	let TestOutcome::Sent(delivery) = service.test(1, hook.id, Some(WebhookEvent::PlayerJoined)).await? else {
		panic!("the first test is not rate limited");
	};
	assert!(delivery.ok, "{:?}", delivery.error);
	assert!(delivery.test);
	assert_eq!(delivery.status_code, Some(204));
	assert_eq!(delivery.message.as_deref(), Some("Steve is here"));
	{
		let bodies = bodies.lock().expect("bodies lock");
		assert_eq!(bodies.len(), 1);
		assert_eq!(bodies[0]["embeds"][0]["description"], "Steve is here");
		assert_eq!(bodies[0]["embeds"][0]["url"], "https://panel.example.com/instances/1");
	}
	let history = service.deliveries(1, hook.id).await?;
	assert_eq!(history.len(), 1);
	assert_eq!(service.list(1).await?[0].last_delivery.as_ref().map(|last| last.ok), Some(true));
	Ok(())
}

#[tokio::test]
async fn failed_sends_are_recorded_with_the_reason() -> Result<()> {
	let (_dir, _db, service) = setup().await?;
	let (url, _) = receiver(404).await?;
	let hook = service.create(1, ADMIN, new_hook(&url)).await?;
	let TestOutcome::Sent(delivery) = service.test(1, hook.id, None).await? else { panic!("not rate limited") };
	assert!(!delivery.ok);
	assert_eq!(delivery.attempts, 1, "a 404 is not retried");
	assert_eq!(delivery.error.as_deref(), Some("404 Not Found"));
	Ok(())
}

#[tokio::test]
async fn addresses_approved_only_for_administrators_are_blocked_when_sending() -> Result<()> {
	let (_dir, db, service) = setup().await?;
	let (url, bodies) = receiver(204).await?;
	let hook = service.create(1, ADMIN, new_hook(&url)).await?;
	sqlx::query("UPDATE webhooks SET allow_private = 0 WHERE id = ?").bind(hook.id).execute(db.pool()).await?;
	let TestOutcome::Sent(delivery) = service.test(1, hook.id, None).await? else { panic!("not rate limited") };
	assert!(!delivery.ok);
	let error = delivery.error.unwrap_or_default();
	assert!(error.contains("private"), "{error}");
	assert!(!error.contains("SECRET"), "{error}");
	assert!(bodies.lock().expect("bodies lock").is_empty());
	Ok(())
}

#[tokio::test]
async fn broken_templates_are_refused_and_previews_use_sample_values() -> Result<()> {
	let (_dir, _db, service) = setup().await?;
	let mut broken = new_hook("http://127.0.0.1/x");
	broken.templates = BTreeMap::from([(WebhookEvent::ServerStarted, "{% if %}".into())]);
	assert!(matches!(service.create(1, ADMIN, broken).await, Err(CommonError::Invalid(_))));
	let mut none = new_hook("http://127.0.0.1/x");
	none.events.clear();
	assert!(matches!(service.create(1, ADMIN, none).await, Err(CommonError::Invalid(_))));
	let preview = service.preview(1, WebhookEvent::PlayerLeft, None).await?;
	assert_eq!(preview, "**Steve** left Survival.");
	Ok(())
}

fn event(topic: &str, data: Value) -> Event {
	Event { topic: topic.into(), data, user: None }
}

#[test]
fn bus_events_become_notices() {
	let mut tracker = EventTracker::default();
	assert!(notice_for(&mut tracker, &event("instance.2.status", json!({ "state": "starting" }))).is_none());
	let started = notice_for(&mut tracker, &event("instance.2.status", json!({ "state": "running" }))).expect("started");
	assert_eq!((started.instance_id, started.event), (2, WebhookEvent::ServerStarted));
	let crashed = notice_for(&mut tracker, &event("instance.2.status", json!({ "state": "crashed" }))).expect("crashed");
	assert_eq!(crashed.event, WebhookEvent::ServerCrashed);

	let finished = json!({ "status": "finished", "snapshot": { "label": "nightly", "size_bytes": 10, "file_count": 3 } });
	let backup = notice_for(&mut tracker, &event("instance.2.backups", finished)).expect("backup");
	assert_eq!(backup.event, WebhookEvent::BackupFinished);
	assert!(matches!(backup.detail, Detail::Backup { files: 3, size_bytes: 10, .. }));
	let failed = notice_for(&mut tracker, &event("instance.2.backups", json!({ "status": "failed", "error": "disk full" }))).expect("failed");
	assert_eq!(failed.event, WebhookEvent::BackupFailed);
	let cancelled = json!({ "status": "failed", "error": "cancelled", "cancelled": true });
	assert!(notice_for(&mut tracker, &event("instance.2.backups", cancelled)).is_none());
	assert!(notice_for(&mut tracker, &event("instance.2.backups", json!({ "status": "restored" }))).is_none());
}
