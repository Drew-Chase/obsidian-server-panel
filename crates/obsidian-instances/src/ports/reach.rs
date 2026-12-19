//! How players reach a port decides which ports it may use. On a self-hosted panel every port is reached directly,
//! so the owner's port range decides. On a hosted panel Java game ports and map ports are reached by name through
//! the host agent, so any port inside the container works, while UDP and other traffic without a host name only
//! arrives on the ports the agent publishes.

use obsidian_common::{CommonError, Result, UserId};
use obsidian_net::Protocol;

use super::ranges::{self, UserPortRange};
use crate::manager::InstanceManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
	/// Java game ports, web maps and Bedrock's IPv6 listener.
	Routed,
	/// Extra ports, Geyser and Bedrock game ports.
	Direct,
}

impl InstanceManager {
	/// The ports a new allocation of `owner` may get, in the order they are tried.
	pub(crate) fn port_candidates<'a>(
		&'a self,
		ranges: &'a [UserPortRange],
		owner: UserId,
		reach: Reach,
		protocol: Protocol,
	) -> Box<dyn Iterator<Item = u16> + Send + 'a> {
		match (self.hosting(), reach) {
			(None, _) => ranges::candidates(ranges, owner),
			(Some(hosting), Reach::Routed) => Box::new(ranges::candidates(&[], owner).filter(move |port| !hosting.is_published(*port))),
			(Some(hosting), Reach::Direct) => Box::new(hosting.ports_for(protocol).into_iter()),
		}
	}

	/// Refuses a port its owner may not choose for this kind of traffic.
	pub(crate) async fn check_port_reach(&self, owner: UserId, port: u16, protocol: Protocol, reach: Reach) -> Result<()> {
		let Some(hosting) = self.hosting() else {
			return ranges::check(&self.port_ranges().await?, owner, port);
		};
		match reach {
			Reach::Routed if hosting.is_published(port) => Err(CommonError::Invalid(format!(
				"port {port} is published for players who connect without a server address, so keep it for extra ports, Geyser or Bedrock"
			))),
			Reach::Direct if !hosting.publishes(port, protocol) => Err(hosting.unpublished(port, protocol)),
			_ => Ok(()),
		}
	}

	/// A server's own game port: reached by name for Java, directly over UDP for Bedrock.
	pub(crate) async fn check_game_port(&self, owner: UserId, port: u16, bedrock: bool) -> Result<()> {
		match bedrock {
			true => self.check_port_reach(owner, port, Protocol::Udp, Reach::Direct).await,
			false => self.check_port_reach(owner, port, Protocol::Tcp, Reach::Routed).await,
		}
	}

	/// Why a stored extra port cannot be reached, on a hosted panel.
	pub(crate) fn unreachable_extra_port(&self, port: u16, protocol: Protocol) -> Option<String> {
		let hosting = self.hosting()?;
		(!hosting.publishes(port, protocol)).then(|| hosting.unpublished_reason(port, protocol))
	}
}
