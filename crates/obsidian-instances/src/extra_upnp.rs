use obsidian_common::InstanceId;
use obsidian_net::Protocol;

use crate::manager::InstanceManager;

impl InstanceManager {
	/// Forwards the extra ports that ask for it while the server runs, each with its own protocol. Only the
	/// difference to what is mapped changes, so editing one port leaves the others' leases alone.
	pub(crate) async fn sync_extra_upnp(&self, id: InstanceId) {
		let wanted = self.wanted_extra_ports(id).await;
		let current = self.live().get(&id).map(|live| live.extra_upnp.clone()).unwrap_or_default();
		let mut kept = Vec::with_capacity(wanted.len());
		for lease in current {
			if wanted.iter().any(|(port, protocol, _)| (*port, *protocol) == lease) {
				kept.push(lease);
			} else {
				self.unmap_extra(id, lease).await;
			}
		}
		let instance_name = match self.get(id).await {
			Ok(instance) => instance.name,
			Err(_) => return,
		};
		for (port, protocol, name) in wanted {
			if kept.contains(&(port, protocol)) {
				continue;
			}
			let description = format!("Obsidian {instance_name} {name}");
			match self.upnp.map(port, protocol, &description).await {
				Ok(()) => kept.push((port, protocol)),
				Err(error) => tracing::warn!(%error, instance = id, port, protocol = protocol.as_str(), "UPnP extra port mapping failed"),
			}
		}
		self.live().entry(id).or_default().extra_upnp = kept;
	}

	pub(crate) async fn unmap_extra_upnp(&self, id: InstanceId) {
		let leases = self.live().get_mut(&id).map(|live| std::mem::take(&mut live.extra_upnp)).unwrap_or_default();
		for lease in leases {
			self.unmap_extra(id, lease).await;
		}
	}

	async fn unmap_extra(&self, id: InstanceId, (port, protocol): (u16, Protocol)) {
		if let Err(error) = self.upnp.unmap(port, protocol).await {
			tracing::warn!(%error, instance = id, port, protocol = protocol.as_str(), "failed to remove an extra port's UPnP mapping");
		}
	}

	async fn wanted_extra_ports(&self, id: InstanceId) -> Vec<(u16, Protocol, String)> {
		if !self.is_active_instance(id) {
			return Vec::new();
		}
		match self.stored_extra_ports(id).await {
			Ok(ports) => ports
				.into_iter()
				.filter(|port| port.upnp && port.conflict.is_none())
				.map(|port| (port.port, port.protocol, port.name))
				.collect(),
			Err(error) => {
				tracing::warn!(%error, instance = id, "could not read the extra ports for UPnP");
				Vec::new()
			}
		}
	}
}
