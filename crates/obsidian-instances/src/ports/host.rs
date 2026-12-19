use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};

use obsidian_common::CommonError;
use obsidian_net::Protocol;

fn bind(address: SocketAddr, protocol: Protocol) -> io::Result<()> {
	match protocol {
		Protocol::Tcp => TcpListener::bind(address).map(drop),
		Protocol::Udp => UdpSocket::bind(address).map(drop),
	}
}

/// Binds the port on every IPv4 and IPv6 interface for a moment. IPv6 only counts when the host has it, since a
/// missing IPv6 stack must not make every port look taken.
pub(crate) fn check(port: u16, protocol: Protocol) -> Result<(), CommonError> {
	let error = match bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)), protocol) {
		Ok(()) => match bind(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)), protocol) {
			Err(error) if error.kind() == ErrorKind::AddrInUse => error,
			_ => return Ok(()),
		},
		Err(error) => error,
	};
	Err(match error.kind() {
		ErrorKind::AddrInUse => CommonError::Conflict(format!("port {port} is in use by another program on this host")),
		_ => CommonError::Conflict(format!("port {port} cannot be opened on this host: {error}")),
	})
}

pub(crate) fn free(port: u16, protocol: Protocol) -> bool {
	check(port, protocol).is_ok()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_listening_port_is_reported_in_use() {
		let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("bind");
		let port = listener.local_addr().expect("address").port();
		assert!(matches!(check(port, Protocol::Tcp), Err(CommonError::Conflict(message)) if message.contains("in use")));
		drop(listener);
		assert!(free(port, Protocol::Tcp));
	}

	#[test]
	fn a_bound_udp_port_is_reported_in_use() {
		let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("bind");
		let port = socket.local_addr().expect("address").port();
		assert!(!free(port, Protocol::Udp));
	}
}
