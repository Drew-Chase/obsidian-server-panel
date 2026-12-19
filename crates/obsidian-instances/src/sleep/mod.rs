//! Sleeping servers. While a server with wake on join is stopped, a light listener holds its port, shows it as sleeping
//! in the server list and starts it when a player tries to join. A start takes the port back before Java binds it.

mod gate;
mod listener;
mod protocol;
mod proxy_header;
mod status;
mod wake;

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use obsidian_common::{CommonError, InstanceId, Result};
use futures_util::future::BoxFuture;
use tokio::task::JoinHandle;

use crate::identity;
use crate::live;
use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::power::PowerAction;

pub(crate) use status::Snapshot;
pub(crate) use wake::Wake;

#[derive(Clone, Default)]
pub(crate) struct Sleepers {
	slots: Arc<Mutex<HashMap<InstanceId, Arc<Slot>>>>,
	closed: Arc<AtomicBool>,
}

#[derive(Default)]
struct Slot {
	listening: tokio::sync::Mutex<Option<Listening>>,
	holds: AtomicUsize,
}

struct Listening {
	port: u16,
	task: JoinHandle<()>,
}

/// Keeps the listener away from the port until dropped.
pub(crate) struct Hold(Arc<Slot>);

impl Drop for Hold {
	fn drop(&mut self) {
		self.0.holds.fetch_sub(1, Ordering::AcqRel);
	}
}

impl Sleepers {
	fn slot(&self, id: InstanceId) -> Arc<Slot> {
		Arc::clone(self.slots.lock().unwrap_or_else(PoisonError::into_inner).entry(id).or_default())
	}

	fn forget(&self, id: InstanceId) {
		self.slots.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
	}
}

/// Stops a listener and waits until its sockets are closed. Returns whether one was listening.
async fn close(listening: Option<Listening>) -> bool {
	let Some(listening) = listening else { return false };
	listening.task.abort();
	let _ = listening.task.await;
	true
}

impl InstanceManager {
	/// Starts or stops the listener so it matches the server's settings and state.
	pub async fn rest(&self, id: InstanceId) {
		let slot = self.sleepers.slot(id);
		let mut listening = slot.listening.lock().await;
		if self.sleepers.closed.load(Ordering::Acquire) || slot.holds.load(Ordering::Acquire) > 0 {
			return;
		}
		let wanted = match self.sleep_target(id).await {
			Ok(wanted) => wanted,
			Err(error) => {
				tracing::warn!(%error, instance = id, "could not decide whether the server sleeps");
				return;
			}
		};
		let listening_on = listening.as_ref().filter(|current| !current.task.is_finished()).map(|current| current.port);
		if let (Some(instance), Some(port)) = (&wanted, listening_on)
			&& instance.port == port
		{
			return;
		}
		if close(listening.take()).await {
			self.mark_sleeping(id, false);
		}
		match wanted {
			Some(instance) => {
				let port = instance.port;
				let mapped = self.live().get(&id).and_then(|live| live.upnp_port).map(|(port, _)| port);
				if mapped.is_some_and(|mapped| mapped != port) {
					self.unmap_idle_game_upnp(id).await;
				}
				*listening = Some(Listening { port, task: tokio::spawn(listener::run(self.clone(), instance)) });
			}
			None if self.restarts.pending(id) => {}
			None => self.unmap_idle_game_upnp(id).await,
		}
	}

	/// Settles every server with wake on join, once the panel has reattached the running ones.
	pub async fn rest_all(&self) -> Result<()> {
		let ids: Vec<InstanceId> = sqlx::query_scalar("SELECT id FROM instances WHERE wake_on_join = 1")
			.fetch_all(self.db.pool())
			.await?;
		for id in ids {
			self.rest(id).await;
		}
		Ok(())
	}

	async fn sleep_target(&self, id: InstanceId) -> Result<Option<Instance>> {
		let instance = match self.get(id).await {
			Ok(instance) => instance,
			Err(CommonError::NotFound(_)) => return Ok(None),
			Err(error) => return Err(error),
		};
		let idle = !self.is_active_instance(id) && !self.restarts.pending(id);
		if !instance.wake_on_join || instance.loader.is_bedrock() || !idle || self.suspension(id).await?.is_some() {
			return Ok(None);
		}
		Ok(Some(instance))
	}

	pub(crate) async fn hold_sleeper(&self, id: InstanceId) -> Hold {
		let slot = self.sleepers.slot(id);
		slot.holds.fetch_add(1, Ordering::AcqRel);
		let closed = close(slot.listening.lock().await.take()).await;
		if closed {
			self.mark_sleeping(id, false);
		}
		Hold(slot)
	}

	/// Closes every listener and keeps them closed, so no player wakes a server while the panel shuts down.
	pub(crate) async fn close_sleepers(&self) {
		self.sleepers.closed.store(true, Ordering::Release);
		let slots: Vec<(InstanceId, Arc<Slot>)> = self
			.sleepers
			.slots
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.iter()
			.map(|(id, slot)| (*id, Arc::clone(slot)))
			.collect();
		for (id, slot) in slots {
			if close(slot.listening.lock().await.take()).await {
				self.mark_sleeping(id, false);
			}
		}
	}

	/// Stops the listener of a server that is being deleted, for good.
	pub(crate) async fn retire_sleeper(&self, id: InstanceId) {
		drop(self.hold_sleeper(id).await);
		self.unmap_idle_game_upnp(id).await;
		self.sleepers.forget(id);
	}

	pub(crate) fn mark_sleeping(&self, id: InstanceId, sleeping: bool) {
		let status = {
			let mut live = self.live();
			let entry = live.entry(id).or_default();
			if entry.status.sleeping == sleeping || (sleeping && live::is_active(entry.status.state)) {
				return;
			}
			entry.status.sleeping = sleeping;
			entry.status.clone()
		};
		self.publish_status(id, &status);
		self.request_route_sync();
	}

	pub fn is_sleeping(&self, id: InstanceId) -> bool {
		self.live().get(&id).is_some_and(|live| live.status.sleeping)
	}

	/// Boxed, because a start can arm the listener that calls this, and the compiler cannot size that cycle.
	pub(crate) fn wake<'a>(
		&'a self,
		instance: &'a Instance,
		properties: &'a BTreeMap<String, String>,
		player: &'a str,
		address: IpAddr,
		eta_secs: Option<u64>,
	) -> BoxFuture<'a, Wake> {
		Box::pin(self.wake_now(instance, properties, player, address, eta_secs))
	}

	async fn wake_now(
		&self,
		instance: &Instance,
		properties: &BTreeMap<String, String>,
		player: &str,
		address: IpAddr,
		eta_secs: Option<u64>,
	) -> Wake {
		let id = instance.id;
		if identity::validate_name(player).is_err() {
			return Wake::InvalidName;
		}
		if self.sleepers.closed.load(Ordering::Acquire) {
			return Wake::Busy;
		}
		if self.is_active_instance(id) {
			return Wake::Starting { eta_secs };
		}
		match gate::refusal(&instance.directory, properties, player, address).await {
			Ok(Some(refusal)) => return Wake::Refused(refusal),
			Ok(None) => {}
			Err(error) => tracing::warn!(%error, instance = id, "could not read the player lists of a sleeping server"),
		}
		let started = self.power(id, PowerAction::Start).await;
		let outcome = if started.is_ok() { "so it is starting" } else { "but it did not start" };
		self.panel_line(id, &format!("{player} tried to join while the server was asleep, {outcome}."));
		match started {
			Ok(()) => {
				if let Some(hook) = self.on_wake.get() {
					hook.woke(instance, player, address).await;
				}
				Wake::Starting { eta_secs }
			}
			Err(_) if self.is_active_instance(id) => Wake::Starting { eta_secs },
			Err(CommonError::Conflict(_) | CommonError::Forbidden(_)) => Wake::Busy,
			Err(_) => Wake::Failed,
		}
	}

	/// Keeps the router forwarding the game port while the server sleeps, so players outside the network can wake it.
	pub(crate) async fn map_sleeping_upnp(&self, instance: &Instance) {
		let mapped = self.live().get(&instance.id).and_then(|live| live.upnp_port).map(|(port, _)| port);
		if !instance.upnp_enabled || mapped == Some(instance.port) {
			return;
		}
		self.map_game_upnp(instance).await;
	}

	pub(crate) async fn unmap_idle_game_upnp(&self, id: InstanceId) {
		if self.is_active_instance(id) {
			return;
		}
		let lease = self.live().get_mut(&id).and_then(|live| live.upnp_port.take());
		if let Some((port, protocol)) = lease
			&& let Err(error) = self.upnp.unmap(port, protocol).await
		{
			tracing::warn!(%error, instance = id, "failed to remove UPnP port mapping");
		}
	}

	/// Stores the status reply of a running server once per run, for the server list while it sleeps.
	pub(crate) fn remember_status(&self, id: InstanceId, raw: &[u8]) {
		let startup_secs = {
			let mut live = self.live();
			let Some(entry) = live.get_mut(&id) else { return };
			if entry.status_remembered {
				return;
			}
			entry.status_remembered = true;
			entry.startup_secs
		};
		let raw = raw.to_vec();
		let manager = self.clone();
		tokio::spawn(async move {
			let Ok(instance) = manager.get(id).await else { return };
			if !instance.wake_on_join {
				if let Some(entry) = manager.live().get_mut(&id) {
					entry.status_remembered = false;
				}
				return;
			}
			let Some(snapshot) = Snapshot::from_reply(&raw, startup_secs, status::software(&instance)) else { return };
			if let Err(error) = snapshot.save(&instance.directory).await {
				tracing::warn!(%error, instance = id, "could not store the server's status for when it sleeps");
			}
		});
	}
}
