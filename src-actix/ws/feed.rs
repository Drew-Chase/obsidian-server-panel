use std::time::Duration;

use obsidian_common::{Event, EventBus};
use serde_json::json;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::time::{Instant, sleep_until};

const RESYNC_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gap {
	Console,
	Everything,
}

impl Gap {
	pub fn frame(self) -> String {
		let scope = match self {
			Self::Console => "console",
			Self::Everything => "everything",
		};
		json!({ "resync": scope }).to_string()
	}
}

pub enum Delivery {
	Event(Event),
	/// Events were missed, so the client has to load the current state again.
	Missed(Gap),
	Closed,
}

/// Both bus channels for one client. A client that falls behind skips to the newest events and is told to resync.
pub struct Feed {
	events: Receiver<Event>,
	bulk: Receiver<Event>,
	gap: Option<Gap>,
	next_resync: Instant,
}

impl Feed {
	pub fn new(bus: &EventBus) -> Self {
		Self { events: bus.subscribe(), bulk: bus.subscribe_bulk(), gap: None, next_resync: Instant::now() }
	}

	/// Safe to drop at any point without losing an event.
	pub async fn next(&mut self) -> Delivery {
		loop {
			let (received, scope) = tokio::select! {
				biased;
				event = self.events.recv() => (event, Gap::Everything),
				() = sleep_until(self.next_resync), if self.gap.is_some() => {
					self.next_resync = Instant::now() + RESYNC_INTERVAL;
					return Delivery::Missed(self.gap.take().unwrap_or(Gap::Console));
				}
				event = self.bulk.recv() => (event, Gap::Console),
			};
			match received {
				Ok(event) => return Delivery::Event(event),
				Err(RecvError::Closed) => return Delivery::Closed,
				Err(RecvError::Lagged(_)) => {
					match scope {
						Gap::Everything => self.events = self.events.resubscribe(),
						Gap::Console => self.bulk = self.bulk.resubscribe(),
					}
					self.gap = self.gap.max(Some(scope));
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use serde_json::Value;

	use super::*;

	#[tokio::test]
	async fn a_console_flood_keeps_status_events_and_asks_for_a_resync() {
		let bus = EventBus::new();
		let mut feed = Feed::new(&bus);
		for _ in 0..10_000 {
			bus.publish_bulk(None, "instance.1.console", Value::Null);
		}
		bus.publish("instance.1.status", Value::Null);
		assert!(matches!(feed.next().await, Delivery::Event(event) if event.topic == "instance.1.status"));
		assert!(matches!(feed.next().await, Delivery::Missed(Gap::Console)));
		bus.publish_bulk(None, "instance.1.console", Value::Null);
		assert!(matches!(feed.next().await, Delivery::Event(event) if event.topic == "instance.1.console"));
	}

	#[tokio::test]
	async fn missed_status_events_ask_for_everything() {
		let bus = EventBus::new();
		let mut feed = Feed::new(&bus);
		for _ in 0..10_000 {
			bus.publish("instance.1.stats", Value::Null);
		}
		assert!(matches!(feed.next().await, Delivery::Missed(Gap::Everything)));
	}
}
