use serde_json::Value;
use tokio::sync::broadcast;

use crate::UserId;

const CHANNEL_CAPACITY: usize = 4096;
const BULK_CAPACITY: usize = 1024;

#[derive(Debug, Clone)]
pub struct Event {
	pub topic: String,
	pub data: Value,
	pub user: Option<UserId>,
}

/// Two channels, so a noisy server can't push out status changes: one for events that matter one by one, and a bulk channel for
/// console lines and progress updates, where a slow listener may miss some.
#[derive(Debug, Clone)]
pub struct EventBus {
	tx: broadcast::Sender<Event>,
	bulk: broadcast::Sender<Event>,
}

impl EventBus {
	pub fn new() -> Self {
		Self { tx: broadcast::channel(CHANNEL_CAPACITY).0, bulk: broadcast::channel(BULK_CAPACITY).0 }
	}

	pub fn publish(&self, topic: impl Into<String>, data: Value) {
		let _ = self.tx.send(Event { topic: topic.into(), data, user: None });
	}

	pub fn publish_to(&self, user: UserId, topic: impl Into<String>, data: Value) {
		let _ = self.tx.send(Event { topic: topic.into(), data, user: Some(user) });
	}

	pub fn publish_bulk(&self, user: Option<UserId>, topic: impl Into<String>, data: Value) {
		let _ = self.bulk.send(Event { topic: topic.into(), data, user });
	}

	pub fn subscribe(&self) -> broadcast::Receiver<Event> {
		self.tx.subscribe()
	}

	pub fn subscribe_bulk(&self) -> broadcast::Receiver<Event> {
		self.bulk.subscribe()
	}
}

impl Default for EventBus {
	fn default() -> Self {
		Self::new()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn console_floods_leave_status_events_alone() {
		let bus = EventBus::new();
		let mut events = bus.subscribe();
		bus.publish("instance.1.status", Value::Null);
		for _ in 0..CHANNEL_CAPACITY * 2 {
			bus.publish_bulk(None, "instance.1.console", Value::Null);
		}
		assert_eq!(events.try_recv().unwrap().topic, "instance.1.status");
	}
}
