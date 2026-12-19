use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{Event, EventBus, EventTracker, InstanceEvent, InstanceId};
use obsidian_instances::{InstanceManager, PlayerChange, player_change};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

use crate::model::WebhookEvent;
use crate::notice::{Detail, Notice};
use crate::service::WebhookService;

/// Crash hints are worked out just after the crashed status goes out, so the message waits for them.
const CRASH_HINT_WAIT: Duration = Duration::from_secs(3);

impl WebhookService {
	pub fn spawn(self: &Arc<Self>, bus: &EventBus, instances: Arc<InstanceManager>) -> [JoinHandle<()>; 2] {
		[self.spawn_status(bus, Arc::clone(&instances)), self.spawn_players(instances)]
	}

	fn spawn_status(self: &Arc<Self>, bus: &EventBus, instances: Arc<InstanceManager>) -> JoinHandle<()> {
		let mut events = bus.subscribe();
		let service = Arc::clone(self);
		tokio::spawn(async move {
			let mut tracker = EventTracker::default();
			loop {
				let event = match events.recv().await {
					Ok(event) => event,
					Err(RecvError::Lagged(skipped)) => {
						tracing::warn!(skipped, "webhooks missed events");
						continue;
					}
					Err(RecvError::Closed) => return,
				};
				match notice_for(&mut tracker, &event) {
					Some(notice) if notice.event == WebhookEvent::ServerCrashed => {
						let (service, instances) = (Arc::clone(&service), Arc::clone(&instances));
						tokio::spawn(async move {
							tokio::time::sleep(CRASH_HINT_WAIT).await;
							let hints = instances.status(notice.instance_id).await.map(|status| status.crash_hints).unwrap_or_default();
							service.dispatch(Notice { detail: Detail::Crash { hints }, ..notice });
						});
					}
					Some(notice) => service.dispatch(notice),
					None => {}
				}
			}
		})
	}

	fn spawn_players(self: &Arc<Self>, instances: Arc<InstanceManager>) -> JoinHandle<()> {
		let mut lines = instances.console_lines();
		let service = Arc::clone(self);
		tokio::spawn(async move {
			loop {
				let line = match lines.recv().await {
					Ok(line) => line,
					Err(RecvError::Lagged(skipped)) => {
						tracing::warn!(skipped, "webhooks missed console lines");
						continue;
					}
					Err(RecvError::Closed) => return,
				};
				let (event, name) = match player_change(&line.text) {
					Some(PlayerChange::Joined(name)) => (WebhookEvent::PlayerJoined, name),
					Some(PlayerChange::Left(name)) => (WebhookEvent::PlayerLeft, name),
					None => continue,
				};
				service.dispatch(Notice::new(line.instance, event, Detail::Player { name }));
			}
		})
	}
}

pub fn backups_topic_instance(topic: &str) -> Option<InstanceId> {
	topic.strip_prefix("instance.")?.strip_suffix(".backups")?.parse().ok()
}

/// Server state changes come from the status snapshots, backups from the backups topic.
pub fn notice_for(tracker: &mut EventTracker, event: &Event) -> Option<Notice> {
	if let Some(instance) = backups_topic_instance(&event.topic) {
		return backup_notice(instance, &event.data);
	}
	let (instance, kind) = tracker.observe(event)?;
	let event = match kind {
		InstanceEvent::Started => WebhookEvent::ServerStarted,
		InstanceEvent::Stopped => WebhookEvent::ServerStopped,
		InstanceEvent::Crashed => WebhookEvent::ServerCrashed,
		InstanceEvent::PlayerJoined | InstanceEvent::Empty => return None,
	};
	Some(Notice::new(instance, event, Detail::None))
}

fn backup_notice(instance: InstanceId, data: &serde_json::Value) -> Option<Notice> {
	match data["status"].as_str()? {
		"finished" => {
			let snapshot = &data["snapshot"];
			let detail = Detail::Backup {
				label: snapshot["label"].as_str().unwrap_or_default().to_owned(),
				size_bytes: snapshot["size_bytes"].as_u64().unwrap_or_default(),
				files: snapshot["file_count"].as_u64().unwrap_or_default(),
			};
			Some(Notice::new(instance, WebhookEvent::BackupFinished, detail))
		}
		"failed" if !data["cancelled"].as_bool().unwrap_or(false) => {
			let error = data["error"].as_str().unwrap_or("unknown error").to_owned();
			Some(Notice::new(instance, WebhookEvent::BackupFailed, Detail::Failure { error }))
		}
		_ => None,
	}
}
