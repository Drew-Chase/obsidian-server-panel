use std::net::IpAddr;

use async_trait::async_trait;
use obsidian_activity::{Action, ActivityLog, Actor, NewActivity, Source};
use obsidian_instances::{Instance, WakeHook};

/// Logs which player woke a sleeping server, since no panel user started it.
pub struct WakeActivity {
	activity: ActivityLog,
}

impl WakeActivity {
	pub fn new(activity: ActivityLog) -> Self {
		Self { activity }
	}
}

#[async_trait]
impl WakeHook for WakeActivity {
	async fn woke(&self, instance: &Instance, player: &str, address: IpAddr) {
		let actor = Actor { source: Source::System, ip: Some(address.to_canonical().to_string()), ..Actor::default() };
		self.activity.record(
			NewActivity::new(instance.id, actor, Action::PowerStart).target(player).details("Woken by a player joining"),
		);
	}
}
