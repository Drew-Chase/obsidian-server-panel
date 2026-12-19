use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::config::HostConfig;
use crate::dns::HostAddresses;

/// The configured public addresses, or those of the default-route interface. Read again on every
/// drift pass, so a changed host address re-points every account.
pub fn host_addresses(config: &HostConfig) -> HostAddresses {
	let v4 = config.public_ipv4.or_else(|| match local_ip_address::local_ip() {
		Ok(IpAddr::V4(ip)) if usable_v4(ip) => {
			if ip.is_private() {
				tracing::warn!(%ip, "the detected IPv4 address is private; set public_ipv4 if the host sits behind NAT");
			}
			Some(ip)
		}
		_ => None,
	});
	let v6 = config.public_ipv6.or_else(|| match local_ip_address::local_ipv6() {
		Ok(IpAddr::V6(ip)) if global_v6(ip) => Some(ip),
		_ => None,
	});
	HostAddresses { v4, v6 }
}

fn usable_v4(ip: Ipv4Addr) -> bool {
	!(ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() || ip.is_broadcast() || ip.is_documentation())
}

/// Leaves out loopback, link-local and unique local addresses, which no player can reach.
pub fn global_v6(ip: Ipv6Addr) -> bool {
	!(ip.is_loopback() || ip.is_unspecified() || ip.is_unicast_link_local() || ip.is_unique_local() || ip.is_multicast() || ip.to_ipv4_mapped().is_some())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_global_v6_addresses_count() {
		assert!(global_v6("2001:4860:4860::8888".parse().unwrap()));
		assert!(!global_v6("fe80::1".parse().unwrap()));
		assert!(!global_v6("fd00::1".parse().unwrap()));
		assert!(!global_v6("::1".parse().unwrap()));
		assert!(!global_v6("::ffff:203.0.113.1".parse().unwrap()));
	}

	#[test]
	fn configured_addresses_win() {
		let config = HostConfig { public_ipv4: Some(Ipv4Addr::new(198, 51, 100, 7)), public_ipv6: Some("2001:db8::7".parse().unwrap()), ..HostConfig::default() };
		let addresses = host_addresses(&config);
		assert_eq!(addresses.v4, Some(Ipv4Addr::new(198, 51, 100, 7)));
		assert_eq!(addresses.families(), 2);
	}
}
