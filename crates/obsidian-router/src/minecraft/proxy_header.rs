use std::io;
use std::net::{IpAddr, SocketAddr};

use ppp::v2::{Builder, Command, Protocol, Version};

/// A PROXY protocol v2 header naming the player's address and the address it connected to.
/// Both sides of a dual-stack listener are written in one family, because the header has no
/// mixed form: IPv4 when both are IPv4 (mapped addresses included), IPv6 otherwise.
pub(crate) fn proxy_v2(client: SocketAddr, local: SocketAddr) -> io::Result<Vec<u8>> {
	let (client, local) = same_family(canonical(client), canonical(local));
	Builder::with_addresses(Version::Two | Command::Proxy, Protocol::Stream, (client, local)).build()
}

fn canonical(addr: SocketAddr) -> SocketAddr {
	SocketAddr::new(addr.ip().to_canonical(), addr.port())
}

fn same_family(a: SocketAddr, b: SocketAddr) -> (SocketAddr, SocketAddr) {
	if a.is_ipv4() == b.is_ipv4() {
		return (a, b);
	}
	(as_v6(a), as_v6(b))
}

fn as_v6(addr: SocketAddr) -> SocketAddr {
	match addr.ip() {
		IpAddr::V4(v4) => SocketAddr::new(IpAddr::V6(v4.to_ipv6_mapped()), addr.port()),
		IpAddr::V6(_) => addr,
	}
}

#[cfg(test)]
mod tests {
	use ppp::v2::{Addresses, Header};

	use super::*;

	const SIGNATURE: [u8; 12] = [0x0D, 0x0A, 0x0D, 0x0A, 0x00, 0x0D, 0x0A, 0x51, 0x55, 0x49, 0x54, 0x0A];

	#[test]
	fn ipv4_headers_have_the_fixed_layout() {
		let bytes = proxy_v2("203.0.113.7:51000".parse().unwrap(), "198.51.100.1:25565".parse().unwrap()).unwrap();
		let mut expected = SIGNATURE.to_vec();
		expected.extend([0x21, 0x11, 0x00, 0x0C]);
		expected.extend([203, 0, 113, 7, 198, 51, 100, 1]);
		expected.extend(51000u16.to_be_bytes());
		expected.extend(25565u16.to_be_bytes());
		assert_eq!(bytes, expected);
	}

	#[test]
	fn mapped_addresses_become_ipv4() {
		let bytes = proxy_v2("[::ffff:203.0.113.7]:51000".parse().unwrap(), "[::ffff:198.51.100.1]:25565".parse().unwrap()).unwrap();
		let header = Header::try_from(bytes.as_slice()).unwrap();
		assert!(matches!(header.addresses, Addresses::IPv4(_)));
	}

	#[test]
	fn mixed_families_are_written_as_ipv6() {
		let bytes = proxy_v2("[2001:db8::7]:51000".parse().unwrap(), "198.51.100.1:25565".parse().unwrap()).unwrap();
		let header = Header::try_from(bytes.as_slice()).unwrap();
		let Addresses::IPv6(addresses) = header.addresses else { panic!("expected IPv6, got {:?}", header.addresses) };
		assert_eq!(addresses.source_address, "2001:db8::7".parse::<std::net::Ipv6Addr>().unwrap());
		assert_eq!(addresses.destination_address, "::ffff:198.51.100.1".parse::<std::net::Ipv6Addr>().unwrap());
		assert_eq!(addresses.source_port, 51000);
	}
}
