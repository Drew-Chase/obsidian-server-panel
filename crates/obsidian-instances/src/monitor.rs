use std::collections::HashMap;
use std::time::Duration;

use chrono::Utc;
use obsidian_common::InstanceId;
use obsidian_runner::RunState;
use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::task::JoinSet;

use crate::bedrock::raknet::probe_bedrock;
use crate::history;
use crate::live::{is_active, stats_topic};
use crate::manager::InstanceManager;
use crate::model::InstanceStats;
use crate::ping::{Probe, probe_server};

const SAMPLE_EVERY: Duration = Duration::from_secs(2);
const PROBE_EVERY_TICKS: u64 = 5;

pub(crate) struct Target {
	id: InstanceId,
	pid: u32,
	port: u16,
	running: bool,
	awaiting_ready: bool,
	bedrock: bool,
	proxy_protocol: bool,
}

pub fn spawn(manager: InstanceManager) {
	tokio::spawn(async move {
		let mut system = match System::new() {
			Ok(system) => system,
			Err(error) => {
				tracing::error!(%error, "system monitor unavailable, stats are disabled");
				return;
			}
		};
		let cores = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f32);
		let mut interval = tokio::time::interval(SAMPLE_EVERY);
		let mut tick: u64 = 0;
		let history = history::spawn_writer(manager.metrics.clone());
		loop {
			interval.tick().await;
			tick = tick.wrapping_add(1);
			let now = Utc::now().timestamp();
			let finished = manager.finished_history(now);
			if !finished.is_empty() {
				let _ = history.send(finished);
			}
			let targets = manager.sample_targets();
			if targets.is_empty() {
				continue;
			}
			let pids: Vec<Pid> = targets.iter().map(|target| Pid::from_u32(target.pid)).collect();
			system = match tokio::task::spawn_blocking(move || {
				system.refresh_processes(ProcessesToUpdate::Some(&pids), true);
				system
			})
			.await
			{
				Ok(system) => system,
				Err(error) => {
					tracing::error!(%error, "system monitor stopped");
					return;
				}
			};
			let probe = tick.is_multiple_of(PROBE_EVERY_TICKS);
			let mut probes = JoinSet::new();
			for target in targets.iter().filter(|target| (probe && target.running) || target.awaiting_ready) {
				let (id, port, bedrock, proxy_protocol) = (target.id, target.port, target.bedrock, target.proxy_protocol);
				probes.spawn(async move { (id, if bedrock { probe_bedrock(port).await } else { probe_server(port, proxy_protocol).await }) });
			}
			let mut results: HashMap<InstanceId, Option<Probe>> = probes.join_all().await.into_iter().collect();
			for target in targets.iter().filter(|target| target.awaiting_ready) {
				if results.get(&target.id).is_some_and(|result| result.as_ref().is_some_and(|probe| probe.modern)) {
					manager.mark_ready(target.id, target.port).await;
				}
			}
			for target in targets {
				let resources = system
					.process(Pid::from_u32(target.pid))
					.map(|process| (process.cpu_usage() / cores, process.memory()));
				let (cpu, memory) = resources.unwrap_or_default();
				let probed = results.remove(&target.id).filter(|result| target.running || result.is_some());
				if target.running
					&& !target.bedrock
					&& let Some(Some(probe)) = &probed
					&& probe.modern
				{
					manager.remember_status(target.id, &probe.raw);
				}
				let players = probed.as_ref().and_then(|result| result.as_ref().map(|probe| probe.online));
				manager.remember_sample(target.id, now, resources, players);
				let stats = manager.update_stats(target.id, |stats| {
					stats.cpu_percent = cpu;
					stats.memory_bytes = memory;
					if let Some(result) = probed {
						let (online, max, motd, names) = match result {
							Some(probe) => (Some(probe.online), Some(probe.max), Some(probe.motd), Some(probe.names)),
							None => (None, None, None, None),
						};
						stats.players_online = online;
						stats.max_players = max;
						stats.motd = motd;
						stats.player_names = names;
					}
				});
				if let Some(stats) = stats {
					manager.publish_stats(target.id, &stats);
				}
			}
		}
	});
}

impl InstanceManager {
	pub(crate) fn sample_targets(&self) -> Vec<Target> {
		self.live()
			.iter()
			.filter(|(_, live)| is_active(live.status.state))
			.filter_map(|(id, live)| {
				Some(Target {
					id: *id,
					pid: live.status.pid?,
					port: live.port,
					running: live.status.state == RunState::Running,
					awaiting_ready: live.status.state == RunState::Starting && live.ping_readiness,
					bedrock: live.bedrock,
					proxy_protocol: live.proxy_protocol,
				})
			})
			.collect()
	}

	pub(crate) fn update_stats(&self, id: InstanceId, change: impl FnOnce(&mut InstanceStats)) -> Option<InstanceStats> {
		self.live().get_mut(&id).map(|live| {
			change(&mut live.stats);
			live.stats.clone()
		})
	}

	pub(crate) fn publish_stats(&self, id: InstanceId, stats: &InstanceStats) {
		self.bus.publish(stats_topic(id), serde_json::to_value(stats).unwrap_or_default());
	}
}
