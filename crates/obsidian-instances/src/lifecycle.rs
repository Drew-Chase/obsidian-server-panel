use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_java::JavaRuntime;
use obsidian_net::{Protocol, UpnpNetwork, UpnpStatus};
use obsidian_runner::{ClientMsg, RunState, RunnerClient, RunnerConfig, RunnerMsg};
use serde_json::json;
use tokio::time::Instant;
use tokio::sync::mpsc;

use crate::bedrock;
use crate::crash;
use crate::install::load_launch;
use crate::limits::{Counted, HeapRequest};
use crate::live::{self, ConsoleLine, console_topic, status_topic};
use crate::manager::InstanceManager;
use crate::model::{Instance, InstanceStats, InstanceStatus, RunnerVersion};
use crate::monitor;
use crate::ports;
use crate::power::Restart;
use crate::readiness;
use crate::settings::{DEFAULT_STOP_TIMEOUT_SECS, STOP_TIMEOUT_KEY};
use crate::ticks;

const CONNECT_ATTEMPTS: usize = 50;
const CONNECT_RETRY: Duration = Duration::from_millis(100);
const WAIT_POLL: Duration = Duration::from_millis(250);
const RESTART_GRACE: Duration = Duration::from_secs(15);
const CRASH_TAIL_LINES: usize = 300;

/// The panel's timezone goes before the server's own arguments, so a zone the server names itself wins.
fn jvm_arguments(instance: &Instance, timezone: Option<String>) -> Vec<String> {
	let mut args = vec![format!("-Xms{}M", instance.memory_min_mb), format!("-Xmx{}M", instance.memory_max_mb)];
	args.extend(timezone);
	args.extend(crate::args::parse_lenient(&instance.jvm_args));
	args
}

fn minecraft_arguments(instance: &Instance) -> Vec<String> {
	crate::args::parse_lenient(&instance.minecraft_args)
}

pub(crate) fn game_protocol(loader: obsidian_common::Loader) -> Protocol {
	if loader.is_bedrock() { Protocol::Udp } else { Protocol::Tcp }
}

fn pid_file_instance(path: &std::path::Path) -> Option<InstanceId> {
	if path.extension()? != "pid" {
		return None;
	}
	path.file_stem()?.to_str()?.parse().ok()
}

impl InstanceManager {
	pub async fn status(&self, id: InstanceId) -> Result<InstanceStatus> {
		Ok(self.current_status(id))
	}

	pub(crate) fn current_status(&self, id: InstanceId) -> InstanceStatus {
		let mut status = self.live().get(&id).map(|live| live.status.clone()).unwrap_or_default();
		status.installing = self.is_installing(id);
		status
	}

	pub async fn stats(&self, id: InstanceId) -> Result<InstanceStats> {
		Ok(self.live().get(&id).map(|live| live.stats.clone()).unwrap_or_default())
	}

	pub fn running_count(&self) -> usize {
		self.live().values().filter(|live| live::is_active(live.status.state)).count()
	}

	pub async fn console_backlog(&self, id: InstanceId, lines: usize) -> Result<Vec<String>> {
		Ok(self.live().get(&id).map_or_else(Vec::new, |live| live.tail(lines)))
	}

	pub async fn start(&self, id: InstanceId) -> Result<()> {
		self.ensure_startable(id)?;
		self.ensure_not_suspended(id).await?;
		if !self.is_active_instance(id) && RunnerClient::connect(&self.paths, id).await.is_ok() {
			return Err(CommonError::Conflict("the server is still stopping".into()));
		}
		let hold = self.hold_sleeper(id).await;
		let started = self.start_awake(id).await;
		drop(hold);
		if started.is_err() {
			self.rest(id).await;
		}
		started
	}

	async fn start_awake(&self, id: InstanceId) -> Result<()> {
		if let Some(hook) = self.pre_start.get()
			&& let Err(error) = hook.before_start(id).await
		{
			tracing::warn!(%error, instance = id, "pre-start hook failed");
		}
		let loader = self.get(id).await?.loader;
		if !loader.is_proxy() && !loader.is_bedrock() {
			self.ensure_rcon_port(id).await?;
		}
		let instance = self.get(id).await?;
		self.ensure_game_port(id, instance.owner_id, instance.port).await?;
		let heap_gate = match loader.is_bedrock() {
			true => {
				self.ensure_bedrock_ports(&instance).await?;
				None
			}
			false => {
				let gate = self.heap_gate.lock().await;
				let heap = HeapRequest {
					instance: Some(id),
					owner: instance.owner_id,
					memory_max_mb: instance.memory_max_mb,
					server_limit_mb: instance.memory_limit_mb,
					committed: true,
				};
				self.check_heap(heap, Counted::Running).await?;
				Some(gate)
			}
		};
		let ping_readiness = readiness::ping_proves_readiness(loader) && ports::bindable_on(instance.port, game_protocol(loader));
		self.reserve(id, &instance, ping_readiness)?;
		drop(heap_gate);
		// Checked again once the server counts as active, so a suspension made meanwhile either refuses this start or halts it.
		let startable = match self.ensure_startable(id) {
			Ok(()) => self.ensure_not_suspended(id).await,
			Err(error) => Err(error),
		};
		if let Err(error) = startable {
			self.set_status(id, InstanceStatus::default());
			return Err(error);
		}
		match self.launch(&instance).await {
			Ok(events) => {
				self.watch(id, events);
				self.map_upnp(&instance).await;
				self.ensure_monitor();
				Ok(())
			}
			Err(error) => {
				self.set_status(id, InstanceStatus::default());
				Err(error)
			}
		}
	}

	pub async fn stop(&self, id: InstanceId) -> Result<()> {
		self.restarts.cancel(id);
		self.request_stop(id).await
	}

	async fn request_stop(&self, id: InstanceId) -> Result<()> {
		if !self.is_active_instance(id) {
			return Err(CommonError::Conflict("the server is not running".into()));
		}
		let timeout_secs = self.stop_timeout().await?;
		self.update_state(id, RunState::Stopping);
		let result = self.command(id, &ClientMsg::Stop { timeout_secs }).await;
		if result.is_err() {
			self.on_detached(id).await;
		}
		result
	}

	pub async fn restart(&self, id: InstanceId) -> Result<()> {
		let restart = self.restarts.begin(id)?;
		let restarted = self.cycle(id, &restart).await;
		drop(restart);
		if !self.is_active_instance(id) {
			self.rest(id).await;
		}
		restarted
	}

	async fn cycle(&self, id: InstanceId, restart: &Restart) -> Result<()> {
		if self.is_active_instance(id) {
			self.request_stop(id).await?;
			let timeout = Duration::from_secs(self.stop_timeout().await?) + RESTART_GRACE;
			self.wait_inactive(id, timeout).await?;
			self.wait_runner_exit(id, timeout).await?;
		}
		if restart.is_cancelled() {
			return Ok(());
		}
		self.start(id).await
	}

	pub async fn stop_all(&self) {
		self.close_sleepers().await;
		let ids: Vec<InstanceId> =
			self.live().iter().filter(|(_, live)| live::is_active(live.status.state)).map(|(id, _)| *id).collect();
		futures_util::future::join_all(ids.into_iter().map(|id| async move {
			if let Err(error) = self.halt(id).await {
				tracing::warn!(%error, instance = id, "server did not stop before shutdown");
			}
		}))
		.await;
	}

	/// Stops the server if it runs and waits until its runner has exited, cancelling any pending restart.
	pub async fn halt(&self, id: InstanceId) -> Result<()> {
		self.restarts.cancel(id);
		self.rest(id).await;
		let stopped = if self.is_active_instance(id) { self.request_stop(id).await } else { Ok(()) };
		let limit = Duration::from_secs(self.stop_timeout().await.unwrap_or(DEFAULT_STOP_TIMEOUT_SECS)) + RESTART_GRACE;
		let exited = self.wait_runner_exit(id, limit).await;
		stopped.and(exited)
	}

	pub async fn kill(&self, id: InstanceId) -> Result<()> {
		self.restarts.cancel(id);
		if !self.is_active_instance(id) {
			return Err(CommonError::Conflict("the server is not running".into()));
		}
		self.command(id, &ClientMsg::Kill).await
	}

	pub async fn send_command(&self, id: InstanceId, line: &str) -> Result<()> {
		if line.contains(['\n', '\r']) {
			return Err(CommonError::Invalid("commands must be a single line".into()));
		}
		if !self.is_active_instance(id) {
			return Err(CommonError::Conflict("the server is not running".into()));
		}
		self.command(id, &ClientMsg::Command { line: line.to_owned() }).await
	}

	pub async fn reattach_all(&self) -> Result<()> {
		self.ensure_monitor();
		let mut entries = tokio::fs::read_dir(&self.paths.runners_dir).await?;
		while let Some(entry) = entries.next_entry().await? {
			let path = entry.path();
			let Some(id) = pid_file_instance(&path) else {
				continue;
			};
			let events = match RunnerClient::connect(&self.paths, id).await {
				Ok(client) => client.subscribe(true).await.ok(),
				Err(_) => None,
			};
			match events {
				Some(events) => {
					let Ok(instance) = self.get(id).await else {
						continue;
					};
					if self.reserve(id, &instance, readiness::ping_proves_readiness(instance.loader)).is_ok() {
						let proxy_protocol = self.configured_proxy_protocol(&instance).await;
						self.set_proxy_protocol(id, proxy_protocol);
						self.watch(id, events);
						self.resume_interrupted_saves(id).await;
						self.map_upnp(&instance).await;
					}
				}
				None => {
					let since = entry.metadata().await.and_then(|meta| meta.modified()).ok().map(DateTime::<Utc>::from);
					let _ = tokio::fs::remove_file(&path).await;
					self.set_status(id, InstanceStatus { state: RunState::Crashed, ..InstanceStatus::default() });
					self.diagnose_crash(id, since).await;
				}
			}
		}
		Ok(())
	}

	pub async fn start_auto_start(&self) -> Result<()> {
		let ids: Vec<InstanceId> = sqlx::query_scalar(
			"SELECT i.id FROM instances i JOIN users o ON o.id = i.owner_id \
			 WHERE i.auto_start = 1 AND i.suspended_at IS NULL AND o.suspended_at IS NULL",
		)
		.fetch_all(self.db.pool())
		.await?;
		for id in ids {
			if self.is_active_instance(id) {
				continue;
			}
			if let Err(error) = self.start(id).await {
				tracing::error!(%error, instance = id, "auto-start failed");
			}
		}
		Ok(())
	}

	pub fn is_active_instance(&self, id: InstanceId) -> bool {
		self.live().get(&id).is_some_and(|live| live::is_active(live.status.state))
	}

	pub(crate) async fn resolve_java(&self, instance: &Instance) -> Result<JavaRuntime> {
		match instance.java_runtime_id {
			Some(id) => self
				.java
				.list()
				.await?
				.into_iter()
				.find(|runtime| runtime.id == id)
				.ok_or_else(|| CommonError::NotFound(format!("java runtime {id}"))),
			None => match self.java_component(instance.id).await? {
				Some(component) => self.java.runtime_for_component(&component).await,
				None => self.java.runtime_for(instance.loader, &instance.mc_version).await,
			},
		}
	}

	pub(crate) async fn java_component(&self, id: InstanceId) -> Result<Option<String>> {
		Ok(sqlx::query_scalar("SELECT java_component FROM instances WHERE id = ?")
			.bind(id)
			.fetch_optional(self.db.pool())
			.await?
			.flatten())
	}

	pub(crate) fn ensure_monitor(&self) {
		if !self.monitor.swap(true, Ordering::AcqRel) {
			monitor::spawn(self.clone());
			crate::bans::spawn_sweeper(self.clone());
		}
	}

	pub(crate) async fn refresh_upnp(&self, before: &Instance, after: &Instance) {
		if before.upnp_enabled == after.upnp_enabled {
			return;
		}
		if self.is_sleeping(after.id) {
			self.unmap_idle_game_upnp(after.id).await;
			self.map_sleeping_upnp(after).await;
			return;
		}
		if !self.is_active_instance(after.id) {
			return;
		}
		self.unmap_upnp(after.id, false).await;
		let port = self.live().get(&after.id).map(|live| live.port);
		if let Some(port) = port {
			self.map_upnp(&Instance { port, ..after.clone() }).await;
		}
	}

	pub async fn upnp_status(&self, id: InstanceId) -> Result<UpnpStatus> {
		let lease = self.live().get(&id).and_then(|live| live.upnp_port);
		match lease {
			Some((port, protocol)) => self.upnp.status(port, protocol).await,
			None => Ok(UpnpStatus::unmapped()),
		}
	}

	pub async fn upnp_network(&self) -> UpnpNetwork {
		self.upnp.network().await
	}

	fn reserve(&self, id: InstanceId, instance: &Instance, ping_readiness: bool) -> Result<()> {
		let port = instance.port;
		let status = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			if live::is_active(entry.status.state) {
				return Err(CommonError::Conflict("the server is already running".into()));
			}
			entry.port = port;
			entry.bedrock = instance.loader.is_bedrock();
			entry.ping_readiness = ping_readiness;
			entry.status_remembered = false;
			entry.console.clear();
			entry.stats = InstanceStats::default();
			entry.status = InstanceStatus {
				state: RunState::Starting,
				pid: None,
				started_at: Some(Utc::now()),
				..InstanceStatus::default()
			};
			entry.status.clone()
		};
		self.publish_status(id, &status);
		Ok(())
	}

	async fn launch(&self, instance: &Instance) -> Result<mpsc::Receiver<RunnerMsg>> {
		self.clear_paused_saves(instance.id).await;
		if instance.loader.is_proxy() {
			self.write_proxy_config(instance).await?;
		} else if instance.loader.is_bedrock() {
			self.write_bedrock_properties(instance).await?;
		} else {
			self.write_managed_properties(instance).await?;
			self.write_link_config(instance).await?;
		}
		let proxy_protocol = self.write_proxy_protocol(instance).await?;
		self.set_proxy_protocol(instance.id, proxy_protocol);
		let launch = load_launch(&instance.directory).await?;
		let console = readiness::console_profile(instance.loader);
		let java = launch.program.is_none();
		let mut config = match launch.program {
			Some(program) => RunnerConfig {
				java: bedrock::program_path(instance, &program)?,
				jvm_args: Vec::new(),
				args: launch.args,
				cwd: instance.directory.clone(),
				env: bedrock::launch_env(&instance.directory),
				console,
				sandbox: None,
			},
			None => {
				let runtime = self.resolve_java(instance).await?;
				let mut jvm_args = jvm_arguments(instance, self.timezone_flag());
				jvm_args.extend(self.geyser_jvm_flag(instance.id).await);
				let mut args = launch.args;
				args.extend(minecraft_arguments(instance));
				RunnerConfig { java: runtime.path, jvm_args, args, cwd: instance.directory.clone(), env: BTreeMap::new(), console, sandbox: None }
			}
		};
		self.add_timezone(&mut config.env);
		self.confine(instance, &mut config, java).await?;
		config.save(&self.paths, instance.id).await?;
		let mut child = obsidian_runner::spawn_detached(&self.paths, instance.id)?;
		tokio::task::spawn_blocking(move || child.wait());
		self.connect_runner(instance.id).await
	}

	async fn connect_runner(&self, id: InstanceId) -> Result<mpsc::Receiver<RunnerMsg>> {
		for _ in 0..CONNECT_ATTEMPTS {
			if let Ok(client) = RunnerClient::connect(&self.paths, id).await {
				return client.subscribe(true).await;
			}
			tokio::time::sleep(CONNECT_RETRY).await;
		}
		Err(CommonError::Other(format!("the supervisor for instance {id} did not start")))
	}

	fn watch(&self, id: InstanceId, mut events: mpsc::Receiver<RunnerMsg>) {
		let manager = self.clone();
		tokio::spawn(async move {
			let mut announced = false;
			while let Some(message) = events.recv().await {
				match message {
					RunnerMsg::Backlog { lines } => manager.on_backlog(id, lines),
					RunnerMsg::Line { text } => manager.on_line(id, text),
					RunnerMsg::Status { state, pid, started_at, runner } => {
						let since = (state == RunState::Crashed).then(|| manager.started_at(id)).flatten();
						let runner = live::is_active(state).then(|| RunnerVersion::from_runner(runner, manager.sandbox_applies()));
						if let Some(runner) = runner.as_ref().filter(|runner| runner.restart_suggested && !announced) {
							announced = true;
							tracing::info!(instance = id, protocol = runner.protocol, build = ?runner.build, "the server runs under a runner from an older panel; restart it to update the runner");
						}
						manager.on_status(id, InstanceStatus { state, pid, started_at, runner, ..InstanceStatus::default() });
						if state == RunState::Crashed {
							manager.diagnose_crash(id, since).await;
						}
					}
					RunnerMsg::Exited { .. } => break,
				}
			}
			manager.on_detached(id).await;
			manager.rest(id).await;
			manager.recover_from_crash(id).await;
		});
	}

	fn on_line(&self, id: InstanceId, text: String) {
		self.record_line(id, text, false);
	}

	fn on_backlog(&self, id: InstanceId, lines: Vec<String>) {
		for text in lines {
			self.record_line(id, text, true);
		}
	}

	fn record_line(&self, id: InstanceId, text: String, replayed: bool) {
		let shown = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			if let Some(tps) = ticks::console_tps(&text) {
				entry.stats.ticks.console_tps = Some(tps);
			}
			let polled_spark = !replayed && entry.spark.observe(&text, Utc::now().timestamp_millis());
			if !replayed && ticks::is_lag_warning(&text) {
				entry.stats.ticks.mark_lag(Utc::now().timestamp_millis());
			}
			entry.roster.observe(&text);
			let hidden = polled_spark
				|| (replayed && self.replay_filter.get().is_some_and(|hides| hides(&text)))
				|| entry.console_filter.as_ref().is_some_and(|filter| filter.hides(&text));
			if !hidden {
				entry.push_console(text.clone());
			}
			!hidden
		};
		if !replayed {
			let _ = self.console_tap.send(ConsoleLine { instance: id, text: text.clone() });
		}
		if shown {
			self.bus.publish_bulk(None, console_topic(id), json!({ "line": text }));
		}
	}

	pub(crate) fn on_status(&self, id: InstanceId, status: InstanceStatus) {
		let start_probe = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			if !live::is_active(status.state) {
				entry.stats = InstanceStats::default();
				entry.roster.clear();
				entry.spark = Default::default();
				if let Some(probe) = entry.probe.take() {
					probe.abort();
				}
			}
			if status.state == RunState::Running && entry.status.state == RunState::Starting {
				entry.startup_secs = status.started_at.and_then(|at| (Utc::now() - at).num_seconds().try_into().ok());
			}
			entry.status = status.clone();
			status.state == RunState::Running && entry.probe.is_none()
		};
		if start_probe {
			self.start_tick_probe(id);
		}
		self.publish_status(id, &status);
	}

	async fn on_detached(&self, id: InstanceId) {
		let lost = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			if let Some(probe) = entry.probe.take() {
				probe.abort();
			}
			live::is_active(entry.status.state).then(|| {
				let since = entry.status.started_at;
				entry.stats = InstanceStats::default();
				entry.roster.clear();
				entry.status = InstanceStatus { state: RunState::Crashed, ..InstanceStatus::default() };
				(entry.status.clone(), since)
			})
		};
		if let Some((status, since)) = lost {
			self.publish_status(id, &status);
			self.diagnose_crash(id, since).await;
		}
		let keep_game = self.get(id).await.is_ok_and(|instance| instance.wake_on_join && !instance.loader.is_bedrock());
		self.unmap_upnp(id, keep_game).await;
	}

	fn started_at(&self, id: InstanceId) -> Option<DateTime<Utc>> {
		self.live().get(&id).and_then(|live| live.status.started_at)
	}

	async fn diagnose_crash(&self, id: InstanceId, since: Option<DateTime<Utc>>) {
		let tail = self.live().get(&id).map_or_else(Vec::new, |live| live.tail(CRASH_TAIL_LINES));
		let report = crash::latest_report(&self.instance_dir(id), since).await;
		let Ok(hints) = tokio::task::spawn_blocking(move || crash::analyze(&tail, report.as_deref())).await else {
			return;
		};
		if hints.is_empty() {
			return;
		}
		let status = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			if entry.status.state != RunState::Crashed {
				return;
			}
			entry.status.crash_hints = hints.clone();
			entry.status.clone()
		};
		self.publish_status(id, &status);
		for hint in hints {
			self.panel_line(id, &format!("Hint: {hint}"));
		}
	}

	pub(crate) fn panel_line(&self, id: InstanceId, text: &str) {
		self.on_line(id, format!("[Obsidian] {text}"));
	}

	fn set_status(&self, id: InstanceId, status: InstanceStatus) {
		self.live().entry(id).or_default().status = status.clone();
		self.publish_status(id, &status);
	}

	fn update_state(&self, id: InstanceId, state: RunState) {
		let status = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			entry.status.state = state;
			entry.status.clone()
		};
		self.publish_status(id, &status);
	}

	pub(crate) fn publish_status(&self, id: InstanceId, status: &InstanceStatus) {
		self.bus.publish(status_topic(id), serde_json::to_value(status).unwrap_or_default());
	}

	async fn supervisor(&self, id: InstanceId) -> Result<RunnerClient> {
		RunnerClient::connect(&self.paths, id)
			.await
			.map_err(|_| CommonError::Conflict("the server supervisor is not reachable".into()))
	}

	pub(crate) async fn command(&self, id: InstanceId, message: &ClientMsg) -> Result<()> {
		let protocol = self.live().get(&id).and_then(|live| live.status.runner.as_ref().map(|runner| runner.protocol));
		if protocol.is_some_and(|protocol| message.min_protocol() > protocol) {
			return Err(CommonError::Conflict("restart the server first: its runner is from an older panel version".into()));
		}
		let mut client = self.supervisor(id).await?;
		client.send(message).await
	}

	async fn stop_timeout(&self) -> Result<u64> {
		let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
			.bind(STOP_TIMEOUT_KEY)
			.fetch_optional(self.db.pool())
			.await?;
		Ok(value.and_then(|value| value.trim().parse().ok()).unwrap_or(DEFAULT_STOP_TIMEOUT_SECS))
	}

	pub(crate) async fn wait_runner_exit(&self, id: InstanceId, limit: Duration) -> Result<()> {
		let pid_file = self.paths.runners_dir.join(format!("{id}.pid"));
		let deadline = Instant::now() + limit;
		while tokio::fs::try_exists(&pid_file).await.unwrap_or(false) {
			if Instant::now() >= deadline {
				return Err(CommonError::Conflict("the server did not stop in time".into()));
			}
			tokio::time::sleep(WAIT_POLL).await;
		}
		Ok(())
	}

	async fn wait_inactive(&self, id: InstanceId, limit: Duration) -> Result<()> {
		let deadline = Instant::now() + limit;
		while self.is_active_instance(id) {
			if Instant::now() >= deadline {
				return Err(CommonError::Conflict("the server did not stop in time".into()));
			}
			tokio::time::sleep(WAIT_POLL).await;
		}
		Ok(())
	}

	async fn map_upnp(&self, instance: &Instance) {
		let mapped = self.live().get(&instance.id).and_then(|live| live.upnp_port).map(|(port, _)| port);
		if instance.upnp_enabled && mapped != Some(instance.port) {
			self.map_game_upnp(instance).await;
		}
		self.sync_map_upnp(instance.id).await;
		self.sync_extra_upnp(instance.id).await;
	}

	pub(crate) async fn map_game_upnp(&self, instance: &Instance) {
		let description = format!("Obsidian {}", instance.name);
		let protocol = game_protocol(instance.loader);
		match self.upnp.map(instance.port, protocol, &description).await {
			Ok(()) => self.live().entry(instance.id).or_default().upnp_port = Some((instance.port, protocol)),
			Err(error) => tracing::warn!(%error, instance = instance.id, "UPnP port mapping failed"),
		}
	}

	/// A sleeping server keeps its game port mapping, because its listener answers there.
	async fn unmap_upnp(&self, id: InstanceId, keep_game: bool) {
		self.unmap_map_upnp(id).await;
		self.unmap_extra_upnp(id).await;
		if keep_game {
			return;
		}
		let lease = self.live().get_mut(&id).and_then(|live| live.upnp_port.take());
		let Some((port, protocol)) = lease else {
			return;
		};
		if let Err(error) = self.upnp.unmap(port, protocol).await {
			tracing::warn!(%error, instance = id, "failed to remove UPnP port mapping");
		}
	}
}
