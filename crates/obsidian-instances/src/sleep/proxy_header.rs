//! On a hosted panel the router may put a PROXY protocol v2 header in front of a connection to a sleeping server. The
//! listener takes the player's address from it, and accepts connections without one too, because the router only sends
//! it to servers set to expect it. Self-hosted panels never read it, since anyone could claim any address with it.

use std::io;
use std::net::SocketAddr;

use ppp::v2::{Addresses, Command, Header, PROTOCOL_PREFIX};
use tokio::io::{AsyncRead, AsyncReadExt};

const FIXED: usize = 16;
/// Addresses take at most 216 bytes (two Unix paths); the rest would be TLVs nobody here reads.
const MAX_BODY: usize = 512;

/// Reads a PROXY v2 header if one is there. Returns the bytes read that belong to the Minecraft exchange, and the
/// player's address.
pub(crate) async fn read<R: AsyncRead + Unpin>(reader: &mut R, peer: SocketAddr) -> io::Result<(Vec<u8>, SocketAddr)> {
	let mut start = vec![reader.read_u8().await?];
	if start[0] != PROTOCOL_PREFIX[0] {
		return Ok((start, peer));
	}
	start.resize(PROTOCOL_PREFIX.len(), 0);
	reader.read_exact(&mut start[1..]).await?;
	if start != PROTOCOL_PREFIX {
		return Ok((start, peer));
	}
	start.resize(FIXED, 0);
	reader.read_exact(&mut start[PROTOCOL_PREFIX.len()..]).await?;
	let body = usize::from(u16::from_be_bytes([start[14], start[15]]));
	if body > MAX_BODY {
		return Err(io::Error::new(io::ErrorKind::InvalidData, "the PROXY header is too long"));
	}
	start.resize(FIXED + body, 0);
	reader.read_exact(&mut start[FIXED..]).await?;
	let header = Header::try_from(start.as_slice())
		.map_err(|error| io::Error::new(io::ErrorKind::InvalidData, format!("the PROXY header is invalid: {error}")))?;
	let source = match (header.command, header.addresses) {
		(Command::Proxy, Addresses::IPv4(ip)) => SocketAddr::from((ip.source_address, ip.source_port)),
		(Command::Proxy, Addresses::IPv6(ip)) => SocketAddr::from((ip.source_address, ip.source_port)),
		_ => peer,
	};
	Ok((Vec::new(), source))
}

#[cfg(test)]
mod tests {
	use std::net::{Ipv4Addr, SocketAddrV4};

	use ppp::v2::{Builder, Protocol, Version};

	use super::*;

	fn agent() -> SocketAddr {
		"172.30.0.1:41000".parse().unwrap()
	}

	fn header(source: SocketAddrV4) -> Vec<u8> {
		let destination = SocketAddrV4::new(Ipv4Addr::new(172, 30, 0, 7), 25565);
		Builder::with_addresses(Version::Two | Command::Proxy, Protocol::Stream, (SocketAddr::V4(source), SocketAddr::V4(destination)))
			.build()
			.unwrap()
	}

	#[tokio::test]
	async fn the_player_address_comes_from_the_header() {
		let player = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 9), 53211);
		let mut bytes = header(player);
		bytes.extend_from_slice(&[0x10, 0x00]);
		let mut reader = bytes.as_slice();
		let (prefix, source) = read(&mut reader, agent()).await.unwrap();
		assert_eq!(source, SocketAddr::V4(player));
		assert!(prefix.is_empty());
		assert_eq!(reader, &[0x10, 0x00]);
	}

	#[tokio::test]
	async fn plain_connections_keep_every_byte() {
		let mut reader: &[u8] = &[0x10, 0x00, 0xff];
		let (prefix, source) = read(&mut reader, agent()).await.unwrap();
		assert_eq!(source, agent());
		assert_eq!(prefix, vec![0x10]);
	}

	#[tokio::test]
	async fn a_packet_of_length_thirteen_is_not_a_header() {
		let packet = [0x0d, 0x00, 0xf2, 0x05, 0x06, b'a', b'.', b'b', b'.', b'c', b'd', 0x63, 0xdd, 0x01];
		let mut reader: &[u8] = &packet;
		let (prefix, source) = read(&mut reader, agent()).await.unwrap();
		assert_eq!(source, agent());
		assert_eq!(prefix, packet[..PROTOCOL_PREFIX.len()]);
		assert_eq!(reader, &packet[PROTOCOL_PREFIX.len()..]);
	}

	#[tokio::test]
	async fn an_oversized_header_is_refused() {
		let mut bytes = PROTOCOL_PREFIX.to_vec();
		bytes.extend_from_slice(&[0x21, 0x11, 0xff, 0xff]);
		let mut reader = bytes.as_slice();
		assert!(read(&mut reader, agent()).await.is_err());
	}
}
