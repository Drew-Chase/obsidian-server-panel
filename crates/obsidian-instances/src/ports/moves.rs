use obsidian_common::{CommonError, InstanceId, Result, UserId};
use obsidian_maps::{DetectedMap, config_text, port_path, read_settings, save_config, set_scalar_entry};
use obsidian_net::Protocol;
use serde::Serialize;
use utoipa::ToSchema;

use super::range::PortRange;
use super::table::{self, PortUse};
use crate::manager::InstanceManager;
use crate::model::UpdateInstance;

/// A port a range change moved, or could not move.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PortMove {
	pub instance_id: InstanceId,
	pub instance_name: String,
	/// `game`, `map:<kind>` for a web map, or `extra:<id>` for an extra port.
	pub purpose: String,
	pub from: u16,
	/// None when the port could not be moved; `error` says why.
	pub to: Option<u16>,
	pub error: Option<String>,
}

impl InstanceManager {
	/// Refuses a range that cannot hold every server of `user` that sits outside it.
	pub(crate) async fn ensure_room(&self, user: UserId, range: PortRange) -> Result<()> {
		let ports: Vec<i64> = sqlx::query_scalar("SELECT port FROM instances WHERE owner_id = ?")
			.bind(user)
			.fetch_all(self.db.pool())
			.await?;
		let needed = ports
			.into_iter()
			.filter(|port| u16::try_from(*port).map_or(true, |port| !range.contains(port)))
			.count();
		if needed == 0 {
			return Ok(());
		}
		let taken = table::taken(&mut *self.db.pool().acquire().await?, Protocol::Tcp).await?;
		let free = super::free_ports(range.ports(), &taken).take(needed).count();
		if free < needed {
			return Err(CommonError::Conflict(format!(
				"{range} has {free} free port(s), but {needed} of this user's servers need a new one"
			)));
		}
		Ok(())
	}

	/// Gives every game and web map port of `user` that lies outside `range` a free port inside it. Server ports are
	/// written to `server.properties` and take effect at the next start, like a change in the settings.
	pub(crate) async fn move_into_range(&self, user: UserId, range: PortRange) -> Vec<PortMove> {
		let servers: Vec<(InstanceId, String, i64)> = match sqlx::query_as("SELECT id, name, port FROM instances WHERE owner_id = ? ORDER BY id")
			.bind(user)
			.fetch_all(self.db.pool())
			.await
		{
			Ok(servers) => servers,
			Err(error) => {
				tracing::warn!(%error, user, "could not read the servers to move into a port range");
				return Vec::new();
			}
		};
		let mut moves = Vec::new();
		for (id, name, port) in servers {
			let port = u16::try_from(port).unwrap_or_default();
			if !range.contains(port) {
				let outcome = self.move_game_port(id, user).await;
				moves.push(PortMove::new(id, &name, PortUse::Game, port, outcome));
			}
			let maps = self.maps(id).await.unwrap_or_default();
			for map in maps.iter().filter(|map| map.settings.enabled && !range.contains(map.settings.port)) {
				let outcome = self.move_map_port(id, user, map).await;
				moves.push(PortMove::new(id, &name, PortUse::Map(map.kind), map.settings.port, outcome));
			}
			let extras = self.stored_extra_ports(id).await.unwrap_or_default();
			for extra in extras.iter().filter(|extra| !range.contains(extra.port)) {
				let outcome = Err(CommonError::Conflict(format!(
					"{} stays on its port, because the panel cannot edit the config of the mod that uses it; pick a port in the range in the server's settings and in that config",
					extra.name
				)));
				moves.push(PortMove::new(id, &name, PortUse::Extra(extra.id), extra.port, outcome));
			}
		}
		moves
	}

	async fn move_game_port(&self, id: InstanceId, owner: UserId) -> Result<u16> {
		let mut outcome = Err(CommonError::Conflict("no free port could be reserved".into()));
		for _ in 0..super::ALLOCATION_ATTEMPTS {
			let port = self.next_free_port(owner).await?;
			outcome = self.update(id, UpdateInstance { port: Some(port), ..Default::default() }).await.map(|_| port);
			if !matches!(outcome, Err(CommonError::Conflict(_))) {
				break;
			}
		}
		outcome
	}

	async fn move_map_port(&self, id: InstanceId, owner: UserId, map: &DetectedMap) -> Result<u16> {
		if !map.editable {
			return Err(CommonError::Conflict(format!("{} is configured by hand; change its port in its config file", map.label)));
		}
		let dir = self.paths.instance_dir(id);
		let Some((relative, text)) = config_text(&dir, map.kind).await? else {
			return Err(CommonError::Conflict(format!("{} has not written its config yet", map.label)));
		};
		let port = self.next_free_port(owner).await?;
		let edited = set_scalar_entry(map.kind, &text, &port_path(map.kind), &port.to_string())?;
		self.claim_map_port(id, map.kind, &read_settings(map.kind, &edited)?).await?;
		save_config(&dir, &relative, &edited).await?;
		Ok(port)
	}
}

impl PortMove {
	fn new(instance_id: InstanceId, name: &str, purpose: PortUse, from: u16, outcome: Result<u16>) -> Self {
		let (to, error) = match outcome {
			Ok(port) => (Some(port), None),
			Err(CommonError::Invalid(reason) | CommonError::Conflict(reason) | CommonError::NotFound(reason)) => (None, Some(reason)),
			Err(error) => (None, Some(error.to_string())),
		};
		Self { instance_id, instance_name: name.to_owned(), purpose: purpose.key().into_owned(), from, to, error }
	}
}
