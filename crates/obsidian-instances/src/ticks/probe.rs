use std::time::Duration;

use chrono::Utc;
use obsidian_common::InstanceId;
use obsidian_rcon::{RconError, RconLink, rcon_address};
use tokio::time::MissedTickBehavior;

use super::{Combined, Outcome, Plan, TickStatus, candidates};
use crate::manager::InstanceManager;
use crate::properties;

const INTERVAL: Duration = Duration::from_secs(5);
/// A server that cannot answer within this is lagging badly, so the probe reports no response instead of waiting.
const COMMAND_LIMIT: Duration = Duration::from_millis(2500);

impl InstanceManager {
	/// Starts reading TPS and MSPT for a running server. Each server has its own task, so a stalled one cannot hold up
	/// the rest.
	pub(crate) fn start_tick_probe(&self, id: InstanceId) {
		let manager = self.clone();
		let handle = tokio::spawn(async move { manager.run_tick_probe(id).await }).abort_handle();
		if let Some(previous) = self.live().get_mut(&id).and_then(|live| live.probe.replace(handle)) {
			previous.abort();
		}
	}

	async fn run_tick_probe(&self, id: InstanceId) {
		let Ok(instance) = self.get(id).await else { return };
		let Some(port) = instance.rcon_port.filter(|_| instance.rcon_enabled) else {
			self.update_stats(id, |stats| stats.ticks.status = TickStatus::Disabled);
			return;
		};
		let stored = match properties::read(&instance.directory).await {
			Ok(stored) => stored,
			Err(error) => {
				tracing::warn!(%error, instance = id, "cannot read server.properties for the tick probe");
				return;
			}
		};
		let password = stored.get("rcon.password").cloned().unwrap_or_default();
		let mut link = RconLink::new(rcon_address(stored.get("server-ip").map(String::as_str), port), password);
		let mut plan = Plan::new(candidates(instance.loader));
		let mut ticker = tokio::time::interval(INTERVAL);
		ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
		loop {
			ticker.tick().await;
			let outcome = sample(id, &mut plan, &mut link).await;
			self.update_stats(id, |stats| stats.ticks.record(&outcome, Utc::now().timestamp_millis()));
			if outcome == Outcome::Unavailable {
				return;
			}
		}
	}
}

async fn sample(id: InstanceId, plan: &mut Plan, link: &mut RconLink) -> Outcome {
	let mut combined = Combined::default();
	let mut from = 0;
	while let Some(index) = plan.next(from, &combined) {
		match link.command(plan.candidates[index].source.command(), COMMAND_LIMIT).await {
			Ok(reply) => plan.absorb(id, index, &reply, &mut combined),
			Err(RconError::NoResponse) => return Outcome::NoResponse,
			Err(_) => return Outcome::Waiting,
		}
		from = index + 1;
	}
	if combined != Combined::default() {
		Outcome::Reading(combined)
	} else if plan.exhausted() {
		Outcome::Unavailable
	} else {
		Outcome::Waiting
	}
}
