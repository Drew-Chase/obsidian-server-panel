//! A server is ready when its console prints its ready line or, for jars that never print it, when it answers a status
//! ping. The runner owns the state, so it is told too and a reattaching panel sees the server as running.

use obsidian_common::{InstanceId, Loader};
use obsidian_runner::{ClientMsg, ConsoleProfile, RunState};

use crate::manager::InstanceManager;

const DONE_LINE: &str = "Done (";
/// BungeeCord and Waterfall never print a "Done (" line. They log this once the listener is bound.
const BUNGEE_LISTENING: &str = "Listening on /";

/// Bukkit servers bind the port and answer status pings with full replies while the worlds still load (Spigot's
/// `late-bind` is off by default). They always print the "Done (" line, so the ping is not used for them.
pub(crate) fn ping_proves_readiness(loader: Loader) -> bool {
	!loader.is_bukkit()
}

/// Velocity prints "Done (" like a game server but stops on `shutdown`; BungeeCord and Waterfall stop on `end`.
pub(crate) fn console_profile(loader: Loader) -> ConsoleProfile {
	let (marker, stop) = match loader {
		Loader::Bedrock => (crate::bedrock::READY_LINE, "stop"),
		Loader::Velocity => (DONE_LINE, "shutdown"),
		Loader::Waterfall | Loader::BungeeCord => (BUNGEE_LISTENING, "end"),
		_ => return ConsoleProfile::default(),
	};
	ConsoleProfile { ready_markers: vec![marker.into()], stop_command: stop.into() }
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
	use obsidian_runner::ConsoleProfile;

	use super::{console_profile, ping_proves_readiness};

	#[test]
	fn bukkit_servers_wait_for_the_done_line() {
		for loader in [Loader::Paper, Loader::Purpur, Loader::Folia, Loader::Spigot, Loader::CraftBukkit] {
			assert!(!ping_proves_readiness(loader), "{loader:?}");
		}
		for loader in [
			Loader::Vanilla,
			Loader::Fabric,
			Loader::Quilt,
			Loader::Forge,
			Loader::NeoForge,
			Loader::Custom,
			Loader::Velocity,
			Loader::Waterfall,
			Loader::BungeeCord,
			Loader::Bedrock,
		] {
			assert!(ping_proves_readiness(loader), "{loader:?}");
		}
	}

	#[test]
	fn proxies_have_their_own_ready_line_and_stop_command() {
		assert_eq!(console_profile(Loader::Paper), ConsoleProfile::default());
		let velocity = console_profile(Loader::Velocity);
		assert_eq!((velocity.ready_markers[0].as_str(), velocity.stop_command.as_str()), ("Done (", "shutdown"));
		let bedrock = console_profile(Loader::Bedrock);
		assert_eq!((bedrock.ready_markers[0].as_str(), bedrock.stop_command.as_str()), ("Server started.", "stop"));
		for loader in [Loader::Waterfall, Loader::BungeeCord] {
			let bungee = console_profile(loader);
			assert_eq!((bungee.ready_markers[0].as_str(), bungee.stop_command.as_str()), ("Listening on /", "end"));
		}
	}
}
