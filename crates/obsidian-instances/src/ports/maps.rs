use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_maps::{DetectedMap, MapKind, MapSettings, detect};
use obsidian_net::Protocol;

use super::table::{self, Owner, PortUse};
use crate::manager::InstanceManager;

impl InstanceManager {
	/// The server's web maps. Their ports are recorded as found, since the map plugins write their own configs, and a
	/// port someone else holds, or one outside the owner's range, is reported on the map instead.
	pub async fn maps(&self, id: InstanceId) -> Result<Vec<DetectedMap>> {
		let mut maps = detect(&self.paths.instance_dir(id)).await?;
		let range = if maps.is_empty() { None } else { self.port_range(self.get(id).await?.owner_id).await?.map(|own| own.range) };
		let mut conn = self.db.pool().acquire().await?;
		for kind in MapKind::ALL {
			let owner = Owner::instance(id, PortUse::Map(kind));
			let Some(map) = maps.iter_mut().find(|map| map.kind == kind && map.settings.enabled) else {
				table::release(&mut conn, owner).await?;
				continue;
			};
			let port = map.settings.port;
			if let Err(CommonError::Invalid(reason)) = super::validate(port) {
				table::release(&mut conn, owner).await?;
				map.port_conflict = Some(format!("port {port} cannot be used: {reason}"));
				continue;
			}
			if let Err(holder) = table::claim(&mut conn, owner, port, Protocol::Tcp).await? {
				map.port_conflict = Some(format!("port {port} is also used by {}", holder.describe(Some(id))));
			} else if let Some(range) = range.filter(|range| !range.contains(port)) {
				map.port_conflict = Some(format!("port {port} is outside the port range {range} of this server's owner"));
			}
		}
		Ok(maps)
	}

	/// Records the port a map settings change leaves the map on, before the change is written. A map that is turned
	/// off gives its port back.
	pub async fn claim_map_port(&self, id: InstanceId, kind: MapKind, settings: &MapSettings) -> Result<()> {
		let owner = Owner::instance(id, PortUse::Map(kind));
		if !settings.enabled {
			return table::release(&mut *self.db.pool().acquire().await?, owner).await;
		}
		let instance = self.get(id).await?;
		if settings.port == instance.port {
			return Err(CommonError::Conflict("the map port cannot be the same as the server port".into()));
		}
		super::validate(settings.port)?;
		self.check_owner_port(instance.owner_id, settings.port).await?;
		self.check_requested_port(settings.port, Some(owner)).await?;
		self.claim_port(owner, settings.port).await
	}
}
