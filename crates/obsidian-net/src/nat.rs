use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::Serialize;
use utoipa::ToSchema;

/// How many address translations sit between the router's WAN side and the internet, judged from the address
/// the router reports for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NatKind {
	/// The router holds a public address, so a mapping on it reaches the internet.
	Single,
	/// The router's own WAN address is private: another router sits in front of it and needs the forward too.
	Double,
	/// The router's WAN address is in the provider's shared 100.64.0.0/10 range, so only the provider can forward.
	CarrierGrade,
	Unknown,
}

pub fn classify(external: IpAddr) -> NatKind {
	match external {
		IpAddr::V4(ip) => classify_v4(ip),
		IpAddr::V6(ip) => classify_v6(ip),
	}
}

fn classify_v4(ip: Ipv4Addr) -> NatKind {
	let [first, second, ..] = ip.octets();
	if ip.is_unspecified() || ip.is_loopback() {
		NatKind::Unknown
	} else if first == 100 && (64..128).contains(&second) {
		NatKind::CarrierGrade
	} else if ip.is_private() || ip.is_link_local() {
		NatKind::Double
	} else {
		NatKind::Single
	}
}

fn classify_v6(ip: Ipv6Addr) -> NatKind {
	let first = ip.segments()[0];
	if ip.is_unspecified() || ip.is_loopback() {
		NatKind::Unknown
	} else if first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80 {
		NatKind::Double
	} else {
		NatKind::Single
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn kind(ip: &str) -> NatKind {
		classify(ip.parse().expect("a valid address"))
	}

	#[test]
	fn private_addresses_mean_a_second_nat() {
		for ip in ["10.0.0.2", "172.16.5.1", "172.31.255.254", "192.168.1.1", "169.254.10.10", "fd12::1", "fe80::1"] {
			assert_eq!(kind(ip), NatKind::Double, "{ip}");
		}
	}

	#[test]
	fn the_shared_range_is_carrier_grade() {
		for ip in ["100.64.0.1", "100.127.255.254"] {
			assert_eq!(kind(ip), NatKind::CarrierGrade, "{ip}");
		}
		for ip in ["100.63.255.255", "100.128.0.1"] {
			assert_eq!(kind(ip), NatKind::Single, "{ip}");
		}
	}

	#[test]
	fn public_addresses_are_a_single_nat() {
		for ip in ["8.8.8.8", "172.32.0.1", "203.0.113.9", "2001:db8::1"] {
			assert_eq!(kind(ip), NatKind::Single, "{ip}");
		}
	}

	#[test]
	fn a_router_without_a_wan_address_is_unknown() {
		for ip in ["0.0.0.0", "127.0.0.1", "::", "::1"] {
			assert_eq!(kind(ip), NatKind::Unknown, "{ip}");
		}
	}
}
