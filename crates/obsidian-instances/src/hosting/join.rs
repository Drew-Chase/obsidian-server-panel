use obsidian_common::Result;
use obsidian_hosting_api::{JAVA_PORT, ServerSlug};
use obsidian_net::Protocol;

use super::Hosting;
use crate::manager::InstanceManager;
use crate::model::Instance;

/// The host players type on a self-hosted panel: the public URL's host name, or the one the browser used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinHost(String);

impl JoinHost {
	/// Takes `host[:port]` or `[v6][:port]` and keeps only the host.
	pub fn from_authority(authority: &str) -> Option<Self> {
		let authority = authority.trim();
		let host = match authority.strip_prefix('[') {
			Some(rest) => &authority[..rest.find(']')? + 2],
			None if authority.matches(':').count() == 1 => authority.split_once(':').map_or(authority, |(host, _)| host),
			None if authority.contains(':') => return Some(Self(format!("[{authority}]"))),
			None => authority,
		};
		(!host.is_empty() && !host.contains(['/', '@', ' '])).then(|| Self(host.to_ascii_lowercase()))
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}
}

fn with_port(host: &str, port: u16, implied: Option<u16>) -> String {
	match implied {
		Some(implied) if implied == port => host.to_owned(),
		_ => format!("{host}:{port}"),
	}
}

fn hosted_address(hosting: &Hosting, instance: &Instance) -> Option<String> {
	if instance.loader.is_bedrock() {
		return hosting.publishes(instance.port, Protocol::Udp).then(|| format!("{}:{}", hosting.account_host(), instance.port));
	}
	ServerSlug::parse(&instance.slug).ok().map(|slug| hosting.server_host(&slug))
}

fn self_hosted_address(host: &JoinHost, instance: &Instance) -> String {
	let implied = (!instance.loader.is_bedrock()).then_some(JAVA_PORT);
	with_port(host.as_str(), instance.port, implied)
}

impl InstanceManager {
	/// What players type to join, or `None` when they cannot join it directly: a server linked behind a proxy only
	/// listens on loopback, and a self-hosted panel needs a host to name.
	pub async fn join_address(&self, instance: &Instance, host: Option<&JoinHost>) -> Result<Option<String>> {
		let linked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM proxy_links WHERE server_id = ?)")
			.bind(instance.id)
			.fetch_one(self.db.pool())
			.await?;
		if linked {
			return Ok(None);
		}
		Ok(match self.hosting() {
			Some(hosting) => hosted_address(hosting, instance),
			None => host.map(|host| self_hosted_address(host, instance)),
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn authorities_lose_their_port() {
		assert_eq!(JoinHost::from_authority("Play.Example.com:1421").unwrap().as_str(), "play.example.com");
		assert_eq!(JoinHost::from_authority("192.168.1.20").unwrap().as_str(), "192.168.1.20");
		assert_eq!(JoinHost::from_authority("[::1]:1421").unwrap().as_str(), "[::1]");
		assert_eq!(JoinHost::from_authority("fe80::1").unwrap().as_str(), "[fe80::1]");
		assert!(JoinHost::from_authority("").is_none());
		assert!(JoinHost::from_authority("[::1").is_none());
	}

	#[test]
	fn the_default_java_port_is_left_out() {
		assert_eq!(with_port("mc.example.com", 25565, Some(JAVA_PORT)), "mc.example.com");
		assert_eq!(with_port("mc.example.com", 25570, Some(JAVA_PORT)), "mc.example.com:25570");
		assert_eq!(with_port("mc.example.com", 25565, None), "mc.example.com:25565");
	}
}
