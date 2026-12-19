mod lease;
mod nat;
mod router;

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use igd_next::{PortMappingProtocol, RemovePortError};
use obsidian_common::{CommonError, Result};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use lease::{Lease, LeaseState, Target};
pub use nat::NatKind;
use router::Router;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
	Tcp,
	Udp,
}

impl Protocol {
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Tcp => "tcp",
			Self::Udp => "udp",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Tcp => "TCP",
			Self::Udp => "UDP",
		}
	}

	pub fn parse(key: &str) -> Option<Self> {
		[Self::Tcp, Self::Udp].into_iter().find(|protocol| protocol.as_str() == key)
	}
}

impl From<Protocol> for PortMappingProtocol {
	fn from(protocol: Protocol) -> Self {
		match protocol {
			Protocol::Tcp => Self::TCP,
			Protocol::Udp => Self::UDP,
		}
	}
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UpnpStatus {
	pub mapped: bool,
	#[schema(value_type = Option<String>)]
	pub external_ip: Option<IpAddr>,
	pub external_port: Option<u16>,
	/// The router only accepted a permanent lease, so the mapping stays on it until the panel removes it.
	pub permanent_lease: bool,
	/// Why the mapping is not active. The panel keeps retrying while this is set.
	pub error: Option<String>,
}

impl UpnpStatus {
	pub fn unmapped() -> Self {
		Self { mapped: false, external_ip: None, external_port: None, permanent_lease: false, error: None }
	}
}

/// What the panel could learn about the router in front of the host.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UpnpNetwork {
	pub router_found: bool,
	/// The address the router reports for its own internet side.
	#[schema(value_type = Option<String>)]
	pub external_ip: Option<IpAddr>,
	pub nat: NatKind,
	pub error: Option<String>,
}

pub(crate) fn other(error: impl std::fmt::Display) -> CommonError {
	CommonError::Other(format!("upnp: {error}"))
}

#[derive(Default)]
pub struct UpnpManager {
	router: Arc<Router>,
	leases: Mutex<HashMap<(u16, Protocol), Lease>>,
	disabled: bool,
}

const DISABLED: &str = "UPnP is off on this panel, because its host forwards the ports";

impl UpnpManager {
	pub fn new() -> Self {
		Self::default()
	}

	/// Never talks to a router: every map is a no-op and nothing is ever mapped. Hosted panels use it.
	pub fn disabled() -> Self {
		Self { disabled: true, ..Self::default() }
	}

	pub fn is_disabled(&self) -> bool {
		self.disabled
	}

	/// Keeps a port forwarded. Only a refused port is an error: when the router cannot be reached or says no,
	/// the mapping is retried in the background, with a new search for the router, until [`Self::unmap`].
	pub async fn map(&self, port: u16, protocol: Protocol, description: &str) -> Result<()> {
		if obsidian_rcon::RCON_PORTS.contains(&port) {
			return Err(CommonError::Invalid(format!("port {port} is reserved for RCON and is never forwarded")));
		}
		if self.disabled {
			return Ok(());
		}
		let target = Target { port, protocol, description: description.to_owned() };
		let state = Arc::new(Mutex::new(LeaseState::default()));
		let healthy = lease::attempt(&self.router, &target, &state).await;
		let task = tokio::spawn(lease::maintain(Arc::clone(&self.router), target, Arc::clone(&state), healthy));
		if let Some(previous) = self.leases().insert((port, protocol), Lease { task, state }) {
			previous.task.abort();
		}
		Ok(())
	}

	pub async fn unmap(&self, port: u16, protocol: Protocol) -> Result<()> {
		let Some(lease) = self.leases().remove(&(port, protocol)) else {
			return Ok(());
		};
		lease.task.abort();
		let placed = lease.state.lock().unwrap_or_else(PoisonError::into_inner).placed;
		if !placed {
			return Ok(());
		}
		self.router
			.run(|found| async move {
				match found.gateway.remove_port(protocol.into(), port).await {
					Err(RemovePortError::NoSuchPortMapping) => Ok(()),
					result => result,
				}
			})
			.await
	}

	pub async fn external_ip(&self) -> Result<IpAddr> {
		if self.disabled {
			return Err(CommonError::Forbidden(DISABLED.to_owned()));
		}
		self.router.run(|found| async move { found.external_ip().await }).await
	}

	pub async fn status(&self, port: u16, protocol: Protocol) -> Result<UpnpStatus> {
		let state = self.leases().get(&(port, protocol)).map(|lease| lease.state.lock().unwrap_or_else(PoisonError::into_inner).clone());
		let Some(state) = state else {
			return Ok(UpnpStatus::unmapped());
		};
		let external_ip = if state.active { self.external_ip().await.ok() } else { None };
		Ok(UpnpStatus {
			mapped: state.active,
			external_ip,
			external_port: state.active.then_some(port),
			permanent_lease: state.active && state.permanent,
			error: state.error,
		})
	}

	/// Asks the router for its own internet address, which tells whether another NAT sits in front of it.
	pub async fn network(&self) -> UpnpNetwork {
		if self.disabled {
			return UpnpNetwork { router_found: false, external_ip: None, nat: NatKind::Unknown, error: Some(DISABLED.to_owned()) };
		}
		match self.external_ip().await {
			Ok(ip) => UpnpNetwork { router_found: true, external_ip: Some(ip), nat: nat::classify(ip), error: None },
			Err(error) => UpnpNetwork {
				router_found: self.router.known().await.is_some(),
				external_ip: None,
				nat: NatKind::Unknown,
				error: Some(error.to_string()),
			},
		}
	}

	fn leases(&self) -> MutexGuard<'_, HashMap<(u16, Protocol), Lease>> {
		self.leases.lock().unwrap_or_else(PoisonError::into_inner)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn never_forwards_an_rcon_port() {
		for port in [*obsidian_rcon::RCON_PORTS.start(), *obsidian_rcon::RCON_PORTS.end()] {
			let error = UpnpManager::new().map(port, Protocol::Tcp, "test").await.expect_err("RCON ports are refused");
			assert!(error.to_string().contains("reserved for RCON"), "{error}");
		}
	}

	#[tokio::test]
	async fn a_port_that_was_never_mapped_has_no_status() {
		let status = UpnpManager::new().status(25565, Protocol::Tcp).await.expect("status");
		assert!(!status.mapped && status.error.is_none() && !status.permanent_lease);
	}

	#[tokio::test]
	async fn a_disabled_manager_never_maps() {
		let upnp = UpnpManager::disabled();
		upnp.map(25565, Protocol::Tcp, "test").await.expect("a no-op");
		assert!(!upnp.status(25565, Protocol::Tcp).await.expect("status").mapped);
		assert!(upnp.network().await.error.is_some());
	}
}
