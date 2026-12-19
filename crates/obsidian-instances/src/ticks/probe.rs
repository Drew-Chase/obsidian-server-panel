use std::time::{Duration, Instant};

use chrono::Utc;
use obsidian_common::InstanceId;
use obsidian_rcon::{RconError, RconLink, rcon_address};
use tokio::time::MissedTickBehavior;

use super::{Combined, Outcome, Plan, TickSource, TickStatus, candidates, parse};
use crate::manager::InstanceManager;
use crate::properties;

const INTERVAL: Duration = Duration::from_secs(5);
/// A server that cannot answer within this is lagging badly, so the probe reports no response instead of waiting.
const COMMAND_LIMIT: Duration = Duration::from_millis(2500);
/// spark's answer lands in the server log, about nine lines each time, so it is asked rarely.
const SPARK_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spark {
	Unknown,
	Present,
	Missing,
}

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
		if instance.loader.is_proxy() || instance.loader.is_bedrock() {
			self.update_stats(id, |stats| stats.ticks.status = TickStatus::Unavailable);
			return;
		}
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
		let mut spark = Spark::Unknown;
		let mut spark_asked: Option<Instant> = None;
		let mut ticker = tokio::time::interval(INTERVAL);
		ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
		loop {
			ticker.tick().await;
			let native = if plan.exhausted() { Outcome::Unavailable } else { sample(id, &mut plan, &mut link).await };
			let wants_spark = match native {
				Outcome::Reading(combined) => combined.incomplete(),
				Outcome::Unavailable => true,
				Outcome::NoResponse | Outcome::Waiting => false,
			};
			if wants_spark && spark != Spark::Missing && spark_asked.is_none_or(|at| at.elapsed() >= SPARK_EVERY) {
				spark_asked = Some(Instant::now());
				spark = self.ask_spark(id, &mut link).await.unwrap_or(spark);
			}
			let outcome = if native == Outcome::Unavailable && spark != Spark::Missing { Outcome::Waiting } else { native };
			self.record_ticks(id, &outcome);
			if plan.exhausted() && spark == Spark::Missing {
				return;
			}
		}
	}

	/// Sends `spark tps`. The reply over RCON is empty when spark is installed, and its output follows in the console.
	async fn ask_spark(&self, id: InstanceId, link: &mut RconLink) -> Option<Spark> {
		if let Some(live) = self.live().get_mut(&id) {
			live.spark.expect_poll();
		}
		let reply = link.command(TickSource::Spark.command(), COMMAND_LIMIT).await.ok()?;
		Some(if parse::is_unknown_command(&reply) { Spark::Missing } else { Spark::Present })
	}

	fn record_ticks(&self, id: InstanceId, outcome: &Outcome) {
		let now = Utc::now().timestamp_millis();
		if let Some(live) = self.live().get_mut(&id) {
			let spark = live.spark.last;
			live.stats.ticks.record(outcome, spark, now);
			let ticks = &live.stats.ticks;
			if ticks.status == TickStatus::Live {
				live.history.ticks(now / 1000, ticks.tps, ticks.mspt);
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
