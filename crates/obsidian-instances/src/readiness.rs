//! A server is ready when its console prints the "Done (" line or, for jars that never print it, when it answers a status
//! ping. The runner owns the state, so it is told too and a reattaching panel sees the server as running.

use obsidian_common::{InstanceId, Loader};
use obsidian_runner::{ClientMsg, RunState};

use crate::manager::InstanceManager;

/// Bukkit servers bind the port and answer status pings with full replies while the worlds still load (Spigot's
/// `late-bind` is off by default). They always print the "Done (" line, so the ping is not used for them.
pub(crate) fn ping_proves_readiness(loader: Loader) -> bool {
	!matches!(loader, Loader::Paper | Loader::Purpur | Loader::Spigot | Loader::CraftBukkit)
}

impl InstanceManager {
	pub(crate) async fn mark_ready(&self, id: InstanceId, port: u16) {
		let status = {
			let live = self.live();
			let Some(entry) = live.get(&id) else { return };
			if entry.status.state != RunState::Starting || !entry.ping_readiness {
				return;
			}
			let mut status = entry.status.clone();
			status.state = RunState::Running;
			status
		};
		self.on_status(id, status);
		self.panel_line(id, &format!("The server answers on port {port}, so it is marked as running."));
		if let Err(error) = self.command(id, &ClientMsg::Ready).await {
			tracing::debug!(%error, instance = id, "could not tell the supervisor the server is ready");
		}
	}
}

#[cfg(test)]
mod tests {
	use obsidian_common::Loader;

	use super::ping_proves_readiness;

	#[test]
	fn bukkit_servers_wait_for_the_done_line() {
		for loader in [Loader::Paper, Loader::Purpur, Loader::Spigot, Loader::CraftBukkit] {
			assert!(!ping_proves_readiness(loader), "{loader:?}");
		}
		for loader in [Loader::Vanilla, Loader::Fabric, Loader::Quilt, Loader::Forge, Loader::NeoForge, Loader::Custom] {
			assert!(ping_proves_readiness(loader), "{loader:?}");
		}
	}
}
