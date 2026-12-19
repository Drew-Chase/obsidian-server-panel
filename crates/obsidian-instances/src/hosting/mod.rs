//! Hosted mode: the panel runs in an account container behind the `obsidian-host` agent. Java players reach a server
//! by name through the agent's router on 25565, so game ports are internal and picked freely. Traffic without a host
//! name (Bedrock, voice chat, Votifier) can only use the host ports the agent publishes into the container.

mod agent;
mod join;
mod proxy_protocol;
mod routes;

use obsidian_common::{CommonError, Result};
use obsidian_hosting_api::{AccountSlug, Domain, PortPurpose, PublishedPort, ServerSlug};
use obsidian_net::Protocol;

pub use agent::AgentClient;
pub use join::JoinHost;
pub(crate) use routes::RouteSync;

use crate::manager::InstanceManager;

#[derive(Debug, Clone)]
pub struct Hosting {
	pub domain: Domain,
	pub account: AccountSlug,
	/// Host ports forwarded to the same port inside the container.
	pub published: Vec<PublishedPort>,
	/// `None` when the agent's address or token is missing, so routes are never pushed.
	pub agent: Option<AgentClient>,
}

impl Hosting {
	/// `{account}.{domain}`: the panel, SFTP and every published port.
	pub fn account_host(&self) -> String {
		self.domain.panel_host(&self.account)
	}

	pub fn server_host(&self, slug: &ServerSlug) -> String {
		self.domain.server_host(slug, &self.account)
	}

	fn extra_ports(&self) -> impl Iterator<Item = &PublishedPort> {
		self.published.iter().filter(|port| port.purpose == PortPurpose::Extra)
	}

	pub fn is_published(&self, port: u16) -> bool {
		self.extra_ports().any(|published| published.port == port)
	}

	pub fn publishes(&self, port: u16, protocol: Protocol) -> bool {
		self.extra_ports().any(|published| published.port == port && carries(published, protocol))
	}

	/// Published ports that carry `protocol`, in the order the agent listed them.
	pub fn ports_for(&self, protocol: Protocol) -> Vec<u16> {
		self.extra_ports().filter(|published| carries(published, protocol)).map(|published| published.port).collect()
	}

	pub(crate) fn unpublished(&self, port: u16, protocol: Protocol) -> CommonError {
		CommonError::Invalid(self.unpublished_reason(port, protocol))
	}

	pub(crate) fn unpublished_reason(&self, port: u16, protocol: Protocol) -> String {
		let listed = self.ports_for(protocol).iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
		let listed = if listed.is_empty() { "none".to_owned() } else { listed };
		format!(
			"{} port {port} is not published to this account, so nobody could reach it. Published {} ports: {listed}",
			protocol.label(),
			protocol.label()
		)
	}
}

fn carries(published: &PublishedPort, protocol: Protocol) -> bool {
	match protocol {
		Protocol::Tcp => published.protocol.tcp(),
		Protocol::Udp => published.protocol.udp(),
	}
}

pub(crate) fn managed(what: &str) -> CommonError {
	CommonError::Forbidden(format!("the hosting provider manages {what} on this panel"))
}

impl InstanceManager {
	/// Turns on hosted mode. Set once at boot, before servers are created or started.
	pub fn set_hosting(&self, hosting: Hosting) {
		let _ = self.hosting.set(hosting);
	}

	pub fn hosting(&self) -> Option<&Hosting> {
		self.hosting.get()
	}

	pub fn is_hosted(&self) -> bool {
		self.hosting.get().is_some()
	}

	/// Refuses a setting the hosting provider owns, such as UPnP or port ranges.
	pub fn refuse_when_hosted(&self, what: &str) -> Result<()> {
		match self.is_hosted() {
			true => Err(managed(what)),
			false => Ok(()),
		}
	}

	pub(crate) fn refuse_upnp(&self, wanted: Option<bool>) -> Result<()> {
		match wanted {
			Some(true) => self.refuse_when_hosted("UPnP"),
			_ => Ok(()),
		}
	}
}
