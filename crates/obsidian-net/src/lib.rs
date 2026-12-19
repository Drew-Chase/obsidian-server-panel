use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{PortMappingProtocol, SearchOptions};
use obsidian_common::{CommonError, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;
use utoipa::ToSchema;

const LEASE_SECS: u32 = 7200;
const RENEW_EVERY: Duration = Duration::from_secs(3600);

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
}

struct Lease {
	renewal: JoinHandle<()>,
}

#[derive(Default)]
pub struct UpnpManager {
	gateway: AsyncMutex<Option<Arc<Gateway<Tokio>>>>,
	leases: Mutex<HashMap<(u16, Protocol), Lease>>,
}

fn other(error: impl std::fmt::Display) -> CommonError {
	CommonError::Other(format!("upnp: {error}"))
}

impl UpnpManager {
	pub fn new() -> Self {
		Self::default()
	}

	pub async fn map(&self, port: u16, protocol: Protocol, description: &str) -> Result<()> {
		if obsidian_rcon::RCON_PORTS.contains(&port) {
			return Err(CommonError::Invalid(format!("port {port} is reserved for RCON and is never forwarded")));
		}
		let gateway = self.gateway().await?;
		let local = SocketAddr::new(local_ip_address::local_ip().map_err(other)?, port);
		gateway
			.add_port(protocol.into(), port, local, LEASE_SECS, description)
			.await
			.map_err(other)?;
		let renewal = tokio::spawn(renew(Arc::clone(&gateway), protocol, port, local, description.to_owned()));
		if let Some(previous) = self.leases().insert((port, protocol), Lease { renewal }) {
			previous.renewal.abort();
		}
		Ok(())
	}

	pub async fn unmap(&self, port: u16, protocol: Protocol) -> Result<()> {
		let Some(lease) = self.leases().remove(&(port, protocol)) else {
			return Ok(());
		};
		lease.renewal.abort();
		self.gateway().await?.remove_port(protocol.into(), port).await.map_err(other)
	}

	pub async fn external_ip(&self) -> Result<IpAddr> {
		self.gateway().await?.get_external_ip().await.map_err(other)
	}

	pub async fn status(&self, port: u16, protocol: Protocol) -> Result<UpnpStatus> {
		let mapped = self.leases().contains_key(&(port, protocol));
		let external_ip = if mapped { self.external_ip().await.ok() } else { None };
		Ok(UpnpStatus { mapped, external_ip, external_port: mapped.then_some(port) })
	}

	async fn gateway(&self) -> Result<Arc<Gateway<Tokio>>> {
		let mut slot = self.gateway.lock().await;
		if let Some(gateway) = slot.as_ref() {
			return Ok(Arc::clone(gateway));
		}
		let gateway = Arc::new(search_gateway(SearchOptions::default()).await.map_err(other)?);
		*slot = Some(Arc::clone(&gateway));
		Ok(gateway)
	}

	fn leases(&self) -> MutexGuard<'_, HashMap<(u16, Protocol), Lease>> {
		self.leases.lock().unwrap_or_else(PoisonError::into_inner)
	}
}

async fn renew(gateway: Arc<Gateway<Tokio>>, protocol: Protocol, port: u16, local: SocketAddr, description: String) {
	let mut ticker = tokio::time::interval(RENEW_EVERY);
	ticker.tick().await;
	loop {
		ticker.tick().await;
		if let Err(error) = gateway.add_port(protocol.into(), port, local, LEASE_SECS, &description).await {
			tracing::warn!(%error, port, protocol = protocol.as_str(), "failed to renew UPnP mapping");
		}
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
}
