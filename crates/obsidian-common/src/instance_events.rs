use std::collections::HashMap;

use serde_json::Value;

use crate::{Event, InstanceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceEvent {
	Started,
	Stopped,
	Crashed,
	PlayerJoined,
	Empty,
}

#[derive(Default)]
struct Seen {
	state: Option<String>,
	players: Option<u64>,
}

/// Turns status and stats snapshots into transitions, since the bus only carries the latest state.
#[derive(Default)]
pub struct EventTracker {
	instances: HashMap<InstanceId, Seen>,
}

impl EventTracker {
	pub fn observe(&mut self, event: &Event) -> Option<(InstanceId, InstanceEvent)> {
		let (id, topic) = event.topic.strip_prefix("instance.")?.split_once('.')?;
		let field = match topic {
			"status" => "state",
			"stats" => "players_online",
			_ => return None,
		};
		let value = event.data.get(field)?;
		let id: InstanceId = id.parse().ok()?;
		let seen = self.instances.entry(id).or_default();
		let kind = match topic {
			"status" => state_change(seen, value.as_str()?),
			_ => players_change(seen, value),
		}?;
		Some((id, kind))
	}
}

fn state_change(seen: &mut Seen, state: &str) -> Option<InstanceEvent> {
	let previous = seen.state.replace(state.to_owned());
	if !matches!(state, "starting" | "running") {
		seen.players = None;
	}
	let previous = previous?;
	match state {
		"running" if previous == "starting" => Some(InstanceEvent::Started),
		"stopped" if matches!(previous.as_str(), "starting" | "running" | "stopping") => Some(InstanceEvent::Stopped),
		"crashed" if previous != "crashed" => Some(InstanceEvent::Crashed),
		_ => None,
	}
}

fn players_change(seen: &mut Seen, players: &Value) -> Option<InstanceEvent> {
	let online = players.as_u64()?;
	match seen.players.replace(online) {
		Some(before) if online > before => Some(InstanceEvent::PlayerJoined),
		Some(0) => None,
		_ if online == 0 => Some(InstanceEvent::Empty),
		_ => None,
	}
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::{EventTracker, InstanceEvent};
	use crate::Event;

	fn event(topic: &str, data: serde_json::Value) -> Event {
		Event { topic: topic.into(), data, user: None }
	}

	#[test]
	fn tracker_derives_transitions_from_status_and_stats() {
		let mut tracker = EventTracker::default();
		assert_eq!(tracker.observe(&event("instance.4.status", json!({ "state": "running" }))), None);
		assert_eq!(tracker.observe(&event("instance.4.console", json!({ "line": "running" }))), None);
		tracker.observe(&event("instance.4.status", json!({ "state": "stopping" })));
		assert_eq!(
			tracker.observe(&event("instance.4.status", json!({ "state": "stopped" }))),
			Some((4, InstanceEvent::Stopped))
		);
		tracker.observe(&event("instance.4.status", json!({ "state": "starting" })));
		assert_eq!(
			tracker.observe(&event("instance.4.status", json!({ "state": "running" }))),
			Some((4, InstanceEvent::Started))
		);
		assert_eq!(
			tracker.observe(&event("instance.4.stats", json!({ "players_online": 0 }))),
			Some((4, InstanceEvent::Empty))
		);
		assert_eq!(tracker.observe(&event("instance.4.stats", json!({ "players_online": 0 }))), None);
		assert_eq!(
			tracker.observe(&event("instance.4.stats", json!({ "players_online": 2 }))),
			Some((4, InstanceEvent::PlayerJoined))
		);
		assert_eq!(
			tracker.observe(&event("instance.4.status", json!({ "state": "crashed" }))),
			Some((4, InstanceEvent::Crashed))
		);
	}
}
