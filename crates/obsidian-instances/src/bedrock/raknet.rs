//! The RakNet unconnected ping that Bedrock clients send to list a server. The pong carries a `;`-separated status:
//! `MCPE;motd;protocol;version;online;max;server id;level name;game mode;...`. Bedrock Dedicated Server answers only
//! once it has started, so a pong doubles as a readiness signal.

use std::time::Duration;

use tokio::net::UdpSocket;

use crate::ping::Probe;

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const LOCALHOST: &str = "127.0.0.1";
const UNCONNECTED_PING: u8 = 0x01;
const UNCONNECTED_PONG: u8 = 0x1c;
const MAGIC: [u8; 16] = [0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78];
const CLIENT_GUID: u64 = 0x4f62_7369_6469_616e;
const PONG_HEADER: usize = 1 + 8 + 8 + MAGIC.len();

fn ping_packet(time: u64) -> Vec<u8> {
	let mut packet = Vec::with_capacity(1 + 8 + MAGIC.len() + 8);
	packet.push(UNCONNECTED_PING);
	packet.extend_from_slice(&time.to_be_bytes());
	packet.extend_from_slice(&MAGIC);
	packet.extend_from_slice(&CLIENT_GUID.to_be_bytes());
	packet
}

fn parse_pong(packet: &[u8]) -> Option<Probe> {
	if packet.first() != Some(&UNCONNECTED_PONG) || packet.get(17..PONG_HEADER)? != MAGIC {
		return None;
	}
	let length = usize::from(u16::from_be_bytes(packet.get(PONG_HEADER..PONG_HEADER + 2)?.try_into().ok()?));
	let status = std::str::from_utf8(packet.get(PONG_HEADER + 2..PONG_HEADER + 2 + length)?).ok()?;
	let fields: Vec<&str> = status.split(';').collect();
	if !matches!(fields.first(), Some(&"MCPE" | &"MCEE")) {
		return None;
	}
	Some(Probe {
		motd: fields.get(1)?.to_string(),
		online: fields.get(4)?.trim().parse().ok()?,
		max: fields.get(5)?.trim().parse().ok()?,
		names: Vec::new(),
		modern: true,
		raw: Vec::new(),
	})
}

pub(crate) async fn probe_bedrock(port: u16) -> Option<Probe> {
	let attempt = async {
		let socket = UdpSocket::bind((LOCALHOST, 0)).await.ok()?;
		socket.connect((LOCALHOST, port)).await.ok()?;
		socket.send(&ping_packet(1)).await.ok()?;
		let mut buffer = [0u8; 1500];
		loop {
			let read = socket.recv(&mut buffer).await.ok()?;
			if let Some(probe) = parse_pong(&buffer[..read]) {
				return Some(probe);
			}
		}
	};
	tokio::time::timeout(PROBE_TIMEOUT, attempt).await.ok().flatten()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn pong(status: &str) -> Vec<u8> {
		let mut packet = vec![UNCONNECTED_PONG];
		packet.extend_from_slice(&1u64.to_be_bytes());
		packet.extend_from_slice(&7u64.to_be_bytes());
		packet.extend_from_slice(&MAGIC);
		packet.extend_from_slice(&(status.len() as u16).to_be_bytes());
		packet.extend_from_slice(status.as_bytes());
		packet
	}

	#[tokio::test]
	async fn a_started_server_answers_with_its_status() {
		let server = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
		let port = server.local_addr().unwrap().port();
		tokio::spawn(async move {
			let mut request = [0u8; 64];
			let (read, from) = server.recv_from(&mut request).await.unwrap();
			assert_eq!(&request[..read], ping_packet(1).as_slice());
			let reply = pong("MCPE;Dedicated Server;800;1.21.80;2;10;123;Bedrock level;Survival;1;19132;19133;");
			server.send_to(&reply, from).await.unwrap();
		});
		let probe = probe_bedrock(port).await.expect("pong");
		assert_eq!((probe.online, probe.max, probe.motd.as_str()), (2, 10, "Dedicated Server"));
		assert!(probe.modern);
	}

	#[test]
	fn other_packets_are_not_a_pong() {
		assert!(parse_pong(&[0x1c, 0, 0]).is_none());
		let mut wrong_magic = pong("MCPE;x;1;1;0;10;");
		wrong_magic[21] = 0;
		assert!(parse_pong(&wrong_magic).is_none());
		assert!(parse_pong(&pong("HTTP;x;1;1;0;10;")).is_none());
		assert!(parse_pong(&pong("MCPE;x;1;1;0;10;")).is_some());
	}

	#[tokio::test]
	async fn a_silent_port_is_not_ready() {
		let port = UdpSocket::bind((LOCALHOST, 0)).await.unwrap().local_addr().unwrap().port();
		assert!(probe_bedrock(port).await.is_none());
	}
}
